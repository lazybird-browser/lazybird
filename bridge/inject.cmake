# Adds the bridge to Ladybird's build without changing Ladybird.
#
# script/build-ladybird configures Ladybird with -DCMAKE_PROJECT_ladybird_INCLUDE=<this file>, which CMake includes at
# the end of Ladybird's project() call. That is before Ladybird has defined any of its targets, so this defers defining
# the bridge until the end of Ladybird's top-level CMakeLists.txt, when every target it links to exists.
#
# NB: CMake creates no subdirectories during deferred calls, so bridge.cmake is included rather than added as one.

set(ZADYBIRD_BRIDGE_SOURCE_DIR "${CMAKE_CURRENT_LIST_DIR}")

# NB: EVAL expands the path now, so that the deferred call does not depend on what the variable holds later.
cmake_language(EVAL CODE "
    cmake_language(DEFER DIRECTORY [[${CMAKE_SOURCE_DIR}]] CALL include [[${ZADYBIRD_BRIDGE_SOURCE_DIR}/bridge.cmake]])
")
