# SPDX-License-Identifier: Apache-2.0
cmake_minimum_required(VERSION 3.22.1)
project(flx_jni LANGUAGES C)

add_library(flx_jni SHARED flx_jni.c)

target_compile_features(flx_jni PRIVATE c_std_11)
target_include_directories(flx_jni PRIVATE
    "${CMAKE_CURRENT_LIST_DIR}/../../../../../../packaging/ffi"
)

find_library(log-lib log)
target_link_libraries(flx_jni PRIVATE ${log-lib} flx_core)
