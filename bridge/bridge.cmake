# This file is not a CMake project of its own. inject.cmake includes it at the end of Ladybird's top-level
# CMakeLists.txt. So the bridge compiles with the same flags, definitions and include paths as Ladybird's libraries. It
# also links to their targets, not to an installed copy of them.

set(lazybird_bridge_sources
    "${LAZYBIRD_BRIDGE_SOURCE_DIR}/Bookmarks.cpp"
    "${LAZYBIRD_BRIDGE_SOURCE_DIR}/DownloadHistory.cpp"
    "${LAZYBIRD_BRIDGE_SOURCE_DIR}/DownloadsPage.cpp"
    "${LAZYBIRD_BRIDGE_SOURCE_DIR}/Engine.cpp"
    "${LAZYBIRD_BRIDGE_SOURCE_DIR}/EnumChecks.cpp"
    "${LAZYBIRD_BRIDGE_SOURCE_DIR}/Extensions.cpp"
    "${LAZYBIRD_BRIDGE_SOURCE_DIR}/Omnibox.cpp"
    "${LAZYBIRD_BRIDGE_SOURCE_DIR}/PictureInPicture.cpp"
    "${LAZYBIRD_BRIDGE_SOURCE_DIR}/Places.cpp"
    "${LAZYBIRD_BRIDGE_SOURCE_DIR}/Suggestions.cpp"
    "${LAZYBIRD_BRIDGE_SOURCE_DIR}/TabHistories.cpp"
    "${LAZYBIRD_BRIDGE_SOURCE_DIR}/View.cpp"
    "${LAZYBIRD_BRIDGE_SOURCE_DIR}/ViewAccessibility.cpp"
    "${LAZYBIRD_BRIDGE_SOURCE_DIR}/ViewContextMenu.cpp"
    "${LAZYBIRD_BRIDGE_SOURCE_DIR}/ViewInput.cpp"
    "${LAZYBIRD_BRIDGE_SOURCE_DIR}/ViewPasskeys.cpp"
    "${LAZYBIRD_BRIDGE_SOURCE_DIR}/ViewPermissions.cpp"
    "${LAZYBIRD_BRIDGE_SOURCE_DIR}/lazybird_bridge.cpp"
    "${LADYBIRD_SOURCE_DIR}/UI/Qt/DownloadPresentation.cpp"
    "${LADYBIRD_SOURCE_DIR}/UI/Qt/SessionHistorySnapshotStorage.cpp"
    "${LADYBIRD_SOURCE_DIR}/UI/Qt/SessionStore.cpp"
)
if (APPLE)
    set(lazybird_bridge_platform_sources
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/ClipboardMacOS.mm"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/DefinitionPopoverMacOS.mm"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/ExternalURLHandlerMacOS.mm"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/LocationMacOS.mm"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/MediaControlsMacOS.mm"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/NotificationsMacOS.mm"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/SpellCheckingMacOS.mm"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/SystemColorsMacOS.mm"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/SystemIdleTimeMacOS.mm"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/SystemPreferencesMacOS.mm"
        "${LADYBIRD_SOURCE_DIR}/UI/Qt/DictionaryLookup.mm"
    )
    set_source_files_properties(${lazybird_bridge_platform_sources} PROPERTIES COMPILE_FLAGS "-fobjc-arc")
elseif (WIN32)
    set(lazybird_bridge_platform_sources
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/ClipboardShell.cpp"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/LocationNone.cpp"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/MediaControlsNone.cpp"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/NotificationsWindows.cpp"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/SpellCheckingNone.cpp"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/SystemColorsWindows.cpp"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/SystemIdleTimeWindows.cpp"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/SystemPreferencesWindows.cpp"
        "${LADYBIRD_SOURCE_DIR}/UI/Qt/DefaultBrowserWindows.cpp"
        "${LADYBIRD_SOURCE_DIR}/UI/Qt/ExternalURLHandlerWindows.cpp"
        "${LADYBIRD_SOURCE_DIR}/UI/Qt/WindowsAssociations.cpp"
    )
    # The names under which Windows lists the browser and the files that it opens.
    set_source_files_properties("${LADYBIRD_SOURCE_DIR}/UI/Qt/DefaultBrowserWindows.cpp" PROPERTIES COMPILE_DEFINITIONS
        "LADYBIRD_WINDOWS_APPLICATION_NAME=\"Lazybird\";LADYBIRD_WINDOWS_APPLICATION_DESCRIPTION=\"A web browser with the Ladybird engine\";LADYBIRD_WINDOWS_PROG_ID=\"LazybirdHTML\""
    )
    # A link whose scheme has this ID stays in the browser.
    set_source_files_properties("${LADYBIRD_SOURCE_DIR}/UI/Qt/ExternalURLHandlerWindows.cpp" PROPERTIES COMPILE_DEFINITIONS
        "LADYBIRD_WINDOWS_PROG_ID=\"LazybirdHTML\""
    )
else()
    set(lazybird_bridge_platform_sources
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/ClipboardShell.cpp"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/LocationNone.cpp"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/MediaControlsNone.cpp"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/NotificationsFreedesktop.cpp"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/SpellCheckingNone.cpp"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/SystemColorsDefault.cpp"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/SystemIdleTimeLinux.cpp"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/SystemPreferencesNone.cpp"
        "${LAZYBIRD_BRIDGE_SOURCE_DIR}/SystemPromptNone.cpp"
        "${LADYBIRD_SOURCE_DIR}/UI/Qt/ExternalURLActivationToken.cpp"
        "${LADYBIRD_SOURCE_DIR}/UI/Qt/ExternalURLHandler.cpp"
    )
endif()
add_library(lazybird_bridge SHARED ${lazybird_bridge_sources} ${lazybird_bridge_platform_sources})

target_include_directories(lazybird_bridge PRIVATE
    "${LAZYBIRD_BRIDGE_SOURCE_DIR}"
    "${LADYBIRD_SOURCE_DIR}"
    "${LADYBIRD_SOURCE_DIR}/Services"
)

# Do not link LibMain. It defines main(), and main() belongs to the Rust binary that loads this library.
target_link_libraries(lazybird_bridge PRIVATE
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
    LibWakeLock
    LibWebView
)
if (APPLE)
    target_link_libraries(lazybird_bridge PRIVATE "-framework AppKit" "-framework CoreText")
elseif (WIN32)
    target_link_libraries(lazybird_bridge PRIVATE advapi32 runtimeobject shlwapi)
else()
    find_package(PkgConfig REQUIRED)
    pkg_check_modules(LAZYBIRD_GIO REQUIRED IMPORTED_TARGET gio-2.0 gio-unix-2.0)
    target_link_libraries(lazybird_bridge PRIVATE PkgConfig::LAZYBIRD_GIO)
endif()

# Export only the functions of lazybird_bridge.h. The shell must not call anything else.
set_target_properties(lazybird_bridge PROPERTIES
    CXX_VISIBILITY_PRESET hidden
    OBJCXX_VISIBILITY_PRESET hidden
    VISIBILITY_INLINES_HIDDEN ON
    # Ladybird turns this on for its own DLLs. With it, the bridge would export all its C++ too.
    WINDOWS_EXPORT_ALL_SYMBOLS OFF
)
ladybird_copy_runtime_dlls(lazybird_bridge)

# The shell runs the helper processes and reads the resources of the Ladybird bundle. So a build of the bridge also
# builds the bundle.
add_dependencies(lazybird_bridge ladybird)
