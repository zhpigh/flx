# SPDX-License-Identifier: Apache-2.0
# DevEco Studio CMake bridge building `libflx_ohos_napi.so` against Rust `libflx_ffi.so`
# and the shared C-ABI contract `packaging/ffi/flx_core.h`.

cmake_minimum_required(VERSION 3.16.0)
project(flx_ohos_napi LANGUAGES C)

set(NATIVERENDER_ROOT_PATH ${CMAKE_CURRENT_SOURCE_DIR})
get_filename_component(FLX_REPO_ROOT "${CMAKE_CURRENT_SOURCE_DIR}/../../../../../.." ABSOLUTE)

include_directories(
    ${NATIVERENDER_ROOT_PATH}
    ${FLX_REPO_ROOT}/packaging/ffi
)

add_library(flx_ohos_napi SHARED flx_ohos_napi.c)

set(FLX_FFI_SO "${CMAKE_CURRENT_SOURCE_DIR}/../../../libs/${OHOS_ARCH}/libflx_ffi.so")
if(EXISTS "${FLX_FFI_SO}")
    add_library(flx_ffi SHARED IMPORTED)
    set_target_properties(flx_ffi PROPERTIES
        IMPORTED_LOCATION "${FLX_FFI_SO}"
        IMPORTED_SONAME "libflx_ffi.so"
    )
    target_link_libraries(flx_ohos_napi PUBLIC libace_napi.z.so flx_ffi)
else()
    # Allow IDE sync & native bridge compilation before Rust cross-compiled .so is dropped in libs/
    target_link_options(flx_ohos_napi PRIVATE -Wl,--unresolved-symbols=ignore-all)
    target_link_libraries(flx_ohos_napi PUBLIC libace_napi.z.so)
endif()
