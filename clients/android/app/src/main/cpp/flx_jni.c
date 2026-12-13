/*
 * SPDX-License-Identifier: Apache-2.0
 *
 * Android JNI glue bridging `FlxNativeBridge.kt` to `packaging/ffi/flx_core.h`.
 */

#include <jni.h>
#include <stdint.h>
#include <stdlib.h>
#include "../../../../../../../packaging/ffi/flx_core.h"

typedef struct flx_jni_protect_ctx {
    JavaVM *jvm;
    jobject callback_global;
    jmethodID protect_method;
} flx_jni_protect_ctx_t;

static int32_t flx_jni_protect_trampoline(int32_t socket_fd, void *user_data) {
    flx_jni_protect_ctx_t *ctx = (flx_jni_protect_ctx_t *)user_data;
    if (ctx == NULL || ctx->jvm == NULL || ctx->callback_global == NULL) {
        return FLX_ERR_NOT_READY;
    }

    JNIEnv *env = NULL;
    int attached = 0;
    jint get_res = (*ctx->jvm)->GetEnv(ctx->jvm, (void **)&env, JNI_VERSION_1_6);
    if (get_res == JNI_EDETACHED) {
        if ((*ctx->jvm)->AttachCurrentThread(ctx->jvm, &env, NULL) != JNI_OK) {
            return FLX_ERR_INTERNAL;
        }
        attached = 1;
    } else if (get_res != JNI_OK || env == NULL) {
        return FLX_ERR_INTERNAL;
    }

    jboolean ok = (*env)->CallBooleanMethod(env, ctx->callback_global, ctx->protect_method, (jint)socket_fd);
    if ((*env)->ExceptionCheck(env)) {
        (*env)->ExceptionClear(env);
        ok = JNI_FALSE;
    }
    if (attached) {
        (*ctx->jvm)->DetachCurrentThread(ctx->jvm);
    }
    return ok == JNI_TRUE ? FLX_OK : FLX_ERR_TUN_FAILED;
}

JNIEXPORT jint JNICALL
Java_dev_flx_android_ffi_FlxNativeBridge_flx_1abi_1version(JNIEnv *env, jobject thiz) {
    (void)env;
    (void)thiz;
    return (jint)flx_abi_version();
}

JNIEXPORT jlong JNICALL
Java_dev_flx_android_ffi_FlxNativeBridge_flx_1engine_1create(JNIEnv *env, jobject thiz, jstring config_json) {
    (void)thiz;
    if (config_json == NULL) {
        return 0;
    }
    const char *raw = (*env)->GetStringUTFChars(env, config_json, NULL);
    flx_engine_t *engine = flx_engine_create(raw);
    (*env)->ReleaseStringUTFChars(env, config_json, raw);
    return (jlong)(uintptr_t)engine;
}

JNIEXPORT void JNICALL
Java_dev_flx_android_ffi_FlxNativeBridge_flx_1engine_1destroy(JNIEnv *env, jobject thiz, jlong handle) {
    (void)env;
    (void)thiz;
    flx_engine_destroy((flx_engine_t *)(uintptr_t)handle);
}

JNIEXPORT jint JNICALL
Java_dev_flx_android_ffi_FlxNativeBridge_flx_1tunnel_1set_1protect_1callback(
    JNIEnv *env,
    jobject thiz,
    jlong handle,
    jobject callback
) {
    (void)thiz;
    flx_engine_t *engine = (flx_engine_t *)(uintptr_t)handle;
    if (callback == NULL) {
        return flx_tunnel_set_protect_callback(engine, NULL, NULL);
    }
    JavaVM *jvm = NULL;
    if ((*env)->GetJavaVM(env, &jvm) != JNI_OK) {
        return FLX_ERR_INTERNAL;
    }
    jclass cls = (*env)->GetObjectClass(env, callback);
    jmethodID mid = (*env)->GetMethodID(env, cls, "protectSocket", "(I)Z");
    if (mid == NULL) {
        return FLX_ERR_INVALID_ARG;
    }
    flx_jni_protect_ctx_t *ctx = (flx_jni_protect_ctx_t *)calloc(1, sizeof(flx_jni_protect_ctx_t));
    if (ctx == NULL) {
        return FLX_ERR_OUT_OF_MEMORY;
    }
    ctx->jvm = jvm;
    ctx->callback_global = (*env)->NewGlobalRef(env, callback);
    ctx->protect_method = mid;
    return flx_tunnel_set_protect_callback(engine, flx_jni_protect_trampoline, ctx);
}

JNIEXPORT jint JNICALL
Java_dev_flx_android_ffi_FlxNativeBridge_flx_1tunnel_1start_1with_1fd(
    JNIEnv *env,
    jobject thiz,
    jlong handle,
    jint tun_fd,
    jstring config_json
) {
    (void)thiz;
    const char *raw = config_json ? (*env)->GetStringUTFChars(env, config_json, NULL) : "{}";
    int32_t rc = flx_tunnel_start_with_fd((flx_engine_t *)(uintptr_t)handle, (int32_t)tun_fd, raw);
    if (config_json != NULL) {
        (*env)->ReleaseStringUTFChars(env, config_json, raw);
    }
    return (jint)rc;
}

JNIEXPORT jint JNICALL
Java_dev_flx_android_ffi_FlxNativeBridge_flx_1tunnel_1stop(JNIEnv *env, jobject thiz, jlong handle) {
    (void)env;
    (void)thiz;
    return (jint)flx_tunnel_stop((flx_engine_t *)(uintptr_t)handle);
}

JNIEXPORT jstring JNICALL
Java_dev_flx_android_ffi_FlxNativeBridge_flx_1engine_1handle_1rpc(
    JNIEnv *env,
    jobject thiz,
    jlong handle,
    jstring rpc_request_json
) {
    (void)thiz;
    const char *raw = rpc_request_json ? (*env)->GetStringUTFChars(env, rpc_request_json, NULL) : "{}";
    flx_json_buffer_t buf = flx_engine_handle_rpc((flx_engine_t *)(uintptr_t)handle, raw);
    if (rpc_request_json != NULL) {
        (*env)->ReleaseStringUTFChars(env, rpc_request_json, raw);
    }
    jstring result = (*env)->NewStringUTF(env, buf.data != NULL ? buf.data : "{}");
    flx_json_buffer_free(buf);
    return result;
}

JNIEXPORT void JNICALL
Java_dev_flx_android_ffi_FlxNativeBridge_flx_1string_1free(JNIEnv *env, jobject thiz, jlong ptr) {
    (void)env;
    (void)thiz;
    flx_string_free((char *)(uintptr_t)ptr);
}

JNIEXPORT void JNICALL
Java_dev_flx_android_ffi_FlxNativeBridge_flx_1json_1buffer_1free(JNIEnv *env, jobject thiz, jlong ptr) {
    (void)env;
    (void)thiz;
    flx_json_buffer_t buf = { (char *)(uintptr_t)ptr, 0, FLX_OK };
    flx_json_buffer_free(buf);
}
