# NeoV8.component: the CLAP plugin as an Audio Unit (AUv2, macOS), through free-audio's clap-wrapper (MIT).
# Built by tools/au/build-au.sh, which bundles NeoV8.clap first; the .clap is embedded in the .component.
cmake_minimum_required(VERSION 3.21)
set(CMAKE_OSX_DEPLOYMENT_TARGET 11.0 CACHE STRING "")
project(NeoV8AU VERSION ${NEOV8_VERSION} LANGUAGES C CXX OBJC OBJCXX)
set(CMAKE_CXX_STANDARD 20)

set(CLAP_WRAPPER_DOWNLOAD_DEPENDENCIES ON CACHE BOOL "" FORCE)
set(CLAP_WRAPPER_BUILD_AUV2 ON CACHE BOOL "" FORCE)
include(FetchContent)
FetchContent_Declare(clap-wrapper
    GIT_REPOSITORY https://github.com/free-audio/clap-wrapper.git
    GIT_TAG c3a2531a5e66572b4246fc64271e2103d0de37bb)
FetchContent_MakeAvailable(clap-wrapper)

add_library(neov8_auv2 MODULE)
target_add_auv2_wrapper(
    TARGET neov8_auv2
    OUTPUT_NAME NeoV8
    BUNDLE_IDENTIFIER io.github.r0main-f.neov8.auv2
    BUNDLE_VERSION ${NEOV8_VERSION}
    # hosts store these codes in projects: never change them
    MANUFACTURER_NAME NeoV8
    MANUFACTURER_CODE NeoV
    SUBTYPE_CODE Voy8
    INSTRUMENT_TYPE aumu
    MACOS_EMBEDDED_CLAP_LOCATION ${NEOV8_CLAP})
