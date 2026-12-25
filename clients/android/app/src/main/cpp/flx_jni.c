/*
 * SPDX-License-Identifier: Apache-2.0
 *
 * Android JNI glue bridging `FlxNativeBridge.kt` to `packaging/ffi/flx_core.h`.
 * Tracks per-engine protect callback contexts under a mutex so GlobalRefs and
 * heap contexts are deterministically released on replacement, stop, or destroy.
 */

#include <jni.h>
#include <pthread.h>
#include <stdint.h>
#include <stdlib.h>
#include "../../../../../../packaging/ffi/flx_core.h"

typedef struct flx_jni_protect_ctx {
    flx_engine_t *engine;
    JavaVM *jvm;
    jobject callback_global;
    jmethodID protect_method;
    struct flx_jni_protect_ctx *next;
} flx_jni_protect_ctx_t;

static pthread_mutex_t g_protect_lock = PTHREAD_MUTEX_INITIALIZER;
static flx_jni_protect_ctx_t *g_protect_head = NULL;

static flx_jni_protect_ctx_t *flx_jni_detach_registry_locked(flx_engine_t *engine) {
    flx_jni_protect_ctx_t **cur = &g_protect_head;
    while (*cur != NULL) {
        if ((*cur)->engine == engine) {
            flx_jni_protect_ctx_t *found = *cur;
            *cur = found->next;
            found->next = NULL;
            return found;
        }
        cur = &(*cur)->next;
    }
    return NULL;
}

static void flx_jni_release_protect_ctx(JNIEnv *env, flx_engine_t *engine) {
    if (engine == NULL) {
        return;
    }
    /* Detach callback in core first so no concurrent outbound dial invokes old ctx. */
    (void)flx_tunnel_set_protect_callback(engine, NULL, NULL);

    pthread_mutex_lock(&g_protect_lock);
    flx_jni_protect_ctx_t *old = flx_jni_detach_registry_locked(engine);
    pthread_mutex_unlock(&g_protect_lock);

    if (old != NULL) {
        if (env != NULL && old->callback_global != NULL) {
            (*env)->DeleteGlobalRef(env, old->callback_global);
        }
        free(old);
    }
}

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
    (void)thiz;
    flx_engine_t *engine = (flx_engine_t *)(uintptr_t)handle;
    flx_jni_release_protect_ctx(env, engine);
    flx_engine_destroy(engine);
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
    if (engine == NULL) {
        return FLX_ERR_INVALID_ARG;
    }

    /* Always clear and free any previous GlobalRef + context before replacing. */
    flx_jni_release_protect_ctx(env, engine);
    if (callback == NULL) {
        return FLX_OK;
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
    ctx->engine = engine;
    ctx->jvm = jvm;
    ctx->callback_global = (*env)->NewGlobalRef(env, callback);
    ctx->protect_method = mid;
    if (ctx->callback_global == NULL) {
        free(ctx);
        return FLX_ERR_OUT_OF_MEMORY;
    }

    int32_t rc = flx_tunnel_set_protect_callback(engine, flx_jni_protect_trampoline, ctx);
    if (rc != FLX_OK) {
        (*env)->DeleteGlobalRef(env, ctx->callback_global);
        free(ctx);
        return (jint)rc;
    }

    pthread_mutex_lock(&g_protect_lock);
    ctx->next = g_protect_head;
    g_protect_head = ctx;
    pthread_mutex_unlock(&g_protect_lock);
    return FLX_OK;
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
    int32_t rc = flx_tunnel_start_with_fd(
        (flx_engine_t *)(uintptr_t)handle,
        (flx_tun_handle_t)(intptr_t)tun_fd,
        raw
    );
    if (config_json != NULL) {
        (*env)->ReleaseStringUTFChars(env, config_json, raw);
    }
    return (jint)rc;
}

JNIEXPORT jint JNICALL
Java_dev_flx_android_ffi_FlxNativeBridge_flx_1tunnel_1stop(JNIEnv *env, jobject thiz, jlong handle) {
    (void)thiz;
    flx_engine_t *engine = (flx_engine_t *)(uintptr_t)handle;
    int32_t rc = flx_tunnel_stop(engine);
    flx_jni_release_protect_ctx(env, engine);
    return (jint)rc;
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

JNIEXPORT jstring JNICALL
Java_dev_flx_android_ffi_FlxNativeBridge_flx_1ffi_1l1_1summary_1json(JNIEnv *env, jobject thiz) {
    (void)thiz;
    char *raw = flx_ffi_l1_summary_json();
    jstring result = (*env)->NewStringUTF(env, raw != NULL ? raw : "{}");
    flx_string_free(raw);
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

/*
 * Static JNI bindings for pure-Java `dev.flx.android.ffi.FlxFfiBridge` (1:1 with `FlxNativeBridge`).
 * Shares the exact same `flx_core.h` C-ABI symbols and thread-safe protect callback registry.
 */

JNIEXPORT jint JNICALL
Java_dev_flx_android_ffi_FlxFfiBridge_flx_1abi_1version(JNIEnv *env, jclass cls) {
    return Java_dev_flx_android_ffi_FlxNativeBridge_flx_1abi_1version(env, (jobject)cls);
}

JNIEXPORT jlong JNICALL
Java_dev_flx_android_ffi_FlxFfiBridge_flx_1engine_1create(JNIEnv *env, jclass cls, jstring config_json) {
    return Java_dev_flx_android_ffi_FlxNativeBridge_flx_1engine_1create(env, (jobject)cls, config_json);
}

JNIEXPORT void JNICALL
Java_dev_flx_android_ffi_FlxFfiBridge_flx_1engine_1destroy(JNIEnv *env, jclass cls, jlong handle) {
    Java_dev_flx_android_ffi_FlxNativeBridge_flx_1engine_1destroy(env, (jobject)cls, handle);
}

JNIEXPORT jint JNICALL
Java_dev_flx_android_ffi_FlxFfiBridge_flx_1tunnel_1set_1protect_1callback(
    JNIEnv *env,
    jclass cls,
    jlong handle,
    jobject callback
) {
    return Java_dev_flx_android_ffi_FlxNativeBridge_flx_1tunnel_1set_1protect_1callback(
        env, (jobject)cls, handle, callback
    );
}

JNIEXPORT jint JNICALL
Java_dev_flx_android_ffi_FlxFfiBridge_flx_1tunnel_1start_1with_1fd(
    JNIEnv *env,
    jclass cls,
    jlong handle,
    jint tun_fd,
    jstring config_json
) {
    return Java_dev_flx_android_ffi_FlxNativeBridge_flx_1tunnel_1start_1with_1fd(
        env, (jobject)cls, handle, tun_fd, config_json
    );
}

JNIEXPORT jint JNICALL
Java_dev_flx_android_ffi_FlxFfiBridge_flx_1tunnel_1stop(JNIEnv *env, jclass cls, jlong handle) {
    return Java_dev_flx_android_ffi_FlxNativeBridge_flx_1tunnel_1stop(env, (jobject)cls, handle);
}

JNIEXPORT jstring JNICALL
Java_dev_flx_android_ffi_FlxFfiBridge_flx_1engine_1handle_1rpc(
    JNIEnv *env,
    jclass cls,
    jlong handle,
    jstring rpc_request_json
) {
    return Java_dev_flx_android_ffi_FlxNativeBridge_flx_1engine_1handle_1rpc(
        env, (jobject)cls, handle, rpc_request_json
    );
}

JNIEXPORT jstring JNICALL
Java_dev_flx_android_ffi_FlxFfiBridge_flx_1ffi_1l1_1summary_1json(JNIEnv *env, jclass cls) {
    return Java_dev_flx_android_ffi_FlxNativeBridge_flx_1ffi_1l1_1summary_1json(env, (jobject)cls);
}

JNIEXPORT void JNICALL
Java_dev_flx_android_ffi_FlxFfiBridge_flx_1string_1free(JNIEnv *env, jclass cls, jlong ptr) {
    Java_dev_flx_android_ffi_FlxNativeBridge_flx_1string_1free(env, (jobject)cls, ptr);
}

JNIEXPORT void JNICALL
Java_dev_flx_android_ffi_FlxFfiBridge_flx_1json_1buffer_1free(JNIEnv *env, jclass cls, jlong ptr) {
    Java_dev_flx_android_ffi_FlxNativeBridge_flx_1json_1buffer_1free(env, (jobject)cls, ptr);
}
