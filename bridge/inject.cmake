# This file adds the bridge to Ladybird's build without a change to Ladybird.
#
# script/build-ladybird configures Ladybird with -DCMAKE_PROJECT_ladybird_INCLUDE=<this file>. CMake includes this file
# at the end of Ladybird's project() call. At that point, Ladybird has defined none of its targets. So this file defers
# the bridge until the end of Ladybird's top-level CMakeLists.txt. Then all the targets that the bridge links to exist.
#
# CMake creates no subdirectories during deferred calls. So include bridge.cmake, and do not add it as a subdirectory.

set(LAZYBIRD_BRIDGE_SOURCE_DIR "${CMAKE_CURRENT_LIST_DIR}")

# EVAL expands the path now. So the deferred call does not depend on a later value of the variable.
cmake_language(EVAL CODE "
    cmake_language(DEFER DIRECTORY [[${CMAKE_SOURCE_DIR}]] CALL include [[${LAZYBIRD_BRIDGE_SOURCE_DIR}/bridge.cmake]])
")
