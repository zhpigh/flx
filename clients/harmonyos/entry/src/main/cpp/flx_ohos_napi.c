/*
 * SPDX-License-Identifier: Apache-2.0
 *
 * HarmonyOS OHOS N-API C11 bridge binding `FlxNativeNapi.d.ts` to `packaging/ffi/flx_core.h`.
 * Uses `napi_ref` + `napi_threadsafe_function` so the ArkTS `protect(socketFd)` callback
 * is properly retained, invoked across core threads, validated, and released without leaks.
 */

#include <napi/native_api.h>
#include <pthread.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include "../../../../../../packaging/ffi/flx_core.h"

typedef struct flx_ohos_protect_call {
    int32_t socket_fd;
    int32_t result_code;
    bool completed;
    pthread_mutex_t mu;
    pthread_cond_t cv;
} flx_ohos_protect_call_t;

typedef struct flx_ohos_protect_ctx {
    flx_engine_t *engine;
    napi_ref fn_ref;
    napi_threadsafe_function tsfn;
    struct flx_ohos_protect_ctx *next;
} flx_ohos_protect_ctx_t;

static pthread_mutex_t g_ohos_protect_lock = PTHREAD_MUTEX_INITIALIZER;
static flx_ohos_protect_ctx_t *g_ohos_protect_head = NULL;

static void flx_ohos_call_js_protect(
    napi_env env,
    napi_value js_cb,
    void *context,
    void *data
) {
    (void)context;
    flx_ohos_protect_call_t *call = (flx_ohos_protect_call_t *)data;
    if (call == NULL) {
        return;
    }

    int32_t rc = FLX_ERR_NOT_READY;
    if (env != NULL && js_cb != NULL) {
        napi_value undefined_val = NULL;
        napi_value arg_fd = NULL;
        napi_value ret_val = NULL;
        napi_get_undefined(env, &undefined_val);
        napi_create_int32(env, call->socket_fd, &arg_fd);
        if (napi_call_function(env, undefined_val, js_cb, 1, &arg_fd, &ret_val) == napi_ok && ret_val != NULL) {
            if (napi_get_value_int32(env, ret_val, &rc) != napi_ok) {
                rc = FLX_OK;
            }
        } else {
            rc = FLX_ERR_TUN_FAILED;
        }
    }

    pthread_mutex_lock(&call->mu);
    call->result_code = rc;
    call->completed = true;
    pthread_cond_signal(&call->cv);
    pthread_mutex_unlock(&call->mu);
}

static int32_t flx_ohos_protect_trampoline(int32_t socket_fd, void *user_data) {
    flx_ohos_protect_ctx_t *ctx = (flx_ohos_protect_ctx_t *)user_data;
    if (ctx == NULL || ctx->tsfn == NULL) {
        return FLX_ERR_NOT_READY;
    }

    flx_ohos_protect_call_t call;
    call.socket_fd = socket_fd;
    call.result_code = FLX_ERR_INTERNAL;
    call.completed = false;
    pthread_mutex_init(&call.mu, NULL);
    pthread_cond_init(&call.cv, NULL);

    napi_status st = napi_call_threadsafe_function(ctx->tsfn, &call, napi_tsfn_blocking);
    if (st != napi_ok) {
        pthread_cond_destroy(&call.cv);
        pthread_mutex_destroy(&call.mu);
        return FLX_ERR_TUN_FAILED;
    }

    pthread_mutex_lock(&call.mu);
    while (!call.completed) {
        pthread_cond_wait(&call.cv, &call.mu);
    }
    int32_t result = call.result_code;
    pthread_mutex_unlock(&call.mu);

    pthread_cond_destroy(&call.cv);
    pthread_mutex_destroy(&call.mu);
    return result;
}

static void flx_ohos_release_protect_ctx(napi_env env, flx_engine_t *engine) {
    if (engine == NULL) {
        return;
    }
    (void)flx_tunnel_set_protect_callback(engine, NULL, NULL);

    pthread_mutex_lock(&g_ohos_protect_lock);
    flx_ohos_protect_ctx_t **cur = &g_ohos_protect_head;
    flx_ohos_protect_ctx_t *old = NULL;
    while (*cur != NULL) {
        if ((*cur)->engine == engine) {
            old = *cur;
            *cur = old->next;
            old->next = NULL;
            break;
        }
        cur = &(*cur)->next;
    }
    pthread_mutex_unlock(&g_ohos_protect_lock);

    if (old != NULL) {
        if (old->tsfn != NULL) {
            napi_release_threadsafe_function(old->tsfn, napi_tsfn_abort);
        }
        if (env != NULL && old->fn_ref != NULL) {
            napi_delete_reference(env, old->fn_ref);
        }
        free(old);
    }
}

static napi_value napi_flx_abi_version(napi_env env, napi_callback_info info) {
    (void)info;
    napi_value out = NULL;
    napi_create_uint32(env, flx_abi_version(), &out);
    return out;
}

static napi_value napi_flx_engine_create(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value args[1] = { NULL };
    napi_get_cb_info(env, info, &argc, args, NULL, NULL);

    size_t str_len = 0;
    napi_get_value_string_utf8(env, args[0], NULL, 0, &str_len);
    char *buf = (char *)calloc(str_len + 1, 1);
    if (buf == NULL) {
        return NULL;
    }
    napi_get_value_string_utf8(env, args[0], buf, str_len + 1, &str_len);
    flx_engine_t *engine = flx_engine_create(buf);
    free(buf);

    napi_value handle = NULL;
    napi_create_bigint_uint64(env, (uint64_t)(uintptr_t)engine, &handle);
    return handle;
}

static napi_value napi_flx_engine_destroy(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value args[1] = { NULL };
    napi_get_cb_info(env, info, &argc, args, NULL, NULL);

    uint64_t raw = 0;
    bool lossless = false;
    napi_get_value_bigint_uint64(env, args[0], &raw, &lossless);
    flx_engine_t *engine = (flx_engine_t *)(uintptr_t)raw;
    flx_ohos_release_protect_ctx(env, engine);
    flx_engine_destroy(engine);
    return NULL;
}

static napi_value napi_flx_tunnel_set_protect_callback(napi_env env, napi_callback_info info) {
    size_t argc = 2;
    napi_value args[2] = { NULL, NULL };
    napi_get_cb_info(env, info, &argc, args, NULL, NULL);

    napi_value out = NULL;
    if (argc < 2) {
        napi_throw_type_error(env, "FLX_INVALID_ARG", "Expected (engineHandle, callback|null)");
        napi_create_int32(env, FLX_ERR_INVALID_ARG, &out);
        return out;
    }

    uint64_t raw = 0;
    bool lossless = false;
    napi_get_value_bigint_uint64(env, args[0], &raw, &lossless);
    flx_engine_t *engine = (flx_engine_t *)(uintptr_t)raw;
    if (engine == NULL) {
        napi_create_int32(env, FLX_ERR_INVALID_ARG, &out);
        return out;
    }

    napi_valuetype cb_type = napi_undefined;
    napi_typeof(env, args[1], &cb_type);
    if (cb_type == napi_null || cb_type == napi_undefined) {
        flx_ohos_release_protect_ctx(env, engine);
        napi_create_int32(env, FLX_OK, &out);
        return out;
    }
    if (cb_type != napi_function) {
        napi_throw_type_error(env, "FLX_INVALID_ARG", "Protect callback must be a function or null");
        napi_create_int32(env, FLX_ERR_INVALID_ARG, &out);
        return out;
    }

    flx_ohos_release_protect_ctx(env, engine);
    flx_ohos_protect_ctx_t *ctx = (flx_ohos_protect_ctx_t *)calloc(1, sizeof(flx_ohos_protect_ctx_t));
    if (ctx == NULL) {
        napi_create_int32(env, FLX_ERR_OUT_OF_MEMORY, &out);
        return out;
    }
    ctx->engine = engine;

    if (napi_create_reference(env, args[1], 1, &ctx->fn_ref) != napi_ok) {
        free(ctx);
        napi_create_int32(env, FLX_ERR_INTERNAL, &out);
        return out;
    }

    napi_value resource_name = NULL;
    napi_create_string_utf8(env, "flx_ohos_protect_cb", NAPI_AUTO_LENGTH, &resource_name);
    if (napi_create_threadsafe_function(
            env, args[1], NULL, resource_name, 0, 1, NULL, NULL, NULL,
            flx_ohos_call_js_protect, &ctx->tsfn) != napi_ok) {
        napi_delete_reference(env, ctx->fn_ref);
        free(ctx);
        napi_create_int32(env, FLX_ERR_INTERNAL, &out);
        return out;
    }

    int32_t rc = flx_tunnel_set_protect_callback(engine, flx_ohos_protect_trampoline, ctx);
    if (rc != FLX_OK) {
        napi_release_threadsafe_function(ctx->tsfn, napi_tsfn_abort);
        napi_delete_reference(env, ctx->fn_ref);
        free(ctx);
        napi_create_int32(env, rc, &out);
        return out;
    }

    pthread_mutex_lock(&g_ohos_protect_lock);
    ctx->next = g_ohos_protect_head;
    g_ohos_protect_head = ctx;
    pthread_mutex_unlock(&g_ohos_protect_lock);

    napi_create_int32(env, FLX_OK, &out);
    return out;
}

static napi_value napi_flx_tunnel_start_with_fd(napi_env env, napi_callback_info info) {
    size_t argc = 3;
    napi_value args[3] = { NULL, NULL, NULL };
    napi_get_cb_info(env, info, &argc, args, NULL, NULL);

    uint64_t raw = 0;
    bool lossless = false;
    int32_t tun_fd = -1;
    napi_get_value_bigint_uint64(env, args[0], &raw, &lossless);
    napi_get_value_int32(env, args[1], &tun_fd);

    size_t str_len = 0;
    napi_get_value_string_utf8(env, args[2], NULL, 0, &str_len);
    char *cfg = (char *)calloc(str_len + 1, 1);
    if (cfg == NULL) {
        return NULL;
    }
    napi_get_value_string_utf8(env, args[2], cfg, str_len + 1, &str_len);
    int32_t rc = flx_tunnel_start_with_fd(
        (flx_engine_t *)(uintptr_t)raw,
        (flx_tun_handle_t)(intptr_t)tun_fd,
        cfg
    );
    free(cfg);

    napi_value out = NULL;
    napi_create_int32(env, rc, &out);
    return out;
}

static napi_value napi_flx_tunnel_stop(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value args[1] = { NULL };
    napi_get_cb_info(env, info, &argc, args, NULL, NULL);

    uint64_t raw = 0;
    bool lossless = false;
    napi_get_value_bigint_uint64(env, args[0], &raw, &lossless);
    flx_engine_t *engine = (flx_engine_t *)(uintptr_t)raw;
    int32_t rc = flx_tunnel_stop(engine);
    flx_ohos_release_protect_ctx(env, engine);

    napi_value out = NULL;
    napi_create_int32(env, rc, &out);
    return out;
}

static napi_value napi_flx_engine_handle_rpc(napi_env env, napi_callback_info info) {
    size_t argc = 2;
    napi_value args[2] = { NULL, NULL };
    napi_get_cb_info(env, info, &argc, args, NULL, NULL);

    uint64_t raw = 0;
    bool lossless = false;
    napi_get_value_bigint_uint64(env, args[0], &raw, &lossless);

    size_t str_len = 0;
    napi_get_value_string_utf8(env, args[1], NULL, 0, &str_len);
    char *req = (char *)calloc(str_len + 1, 1);
    if (req == NULL) {
        return NULL;
    }
    napi_get_value_string_utf8(env, args[1], req, str_len + 1, &str_len);

    flx_json_buffer_t res = flx_engine_handle_rpc((flx_engine_t *)(uintptr_t)raw, req);
    free(req);

    napi_value out = NULL;
    napi_create_string_utf8(env, res.data != NULL ? res.data : "{}", NAPI_AUTO_LENGTH, &out);
    flx_json_buffer_free(res);
    return out;
}

static napi_value napi_flx_ffi_l1_summary_json(napi_env env, napi_callback_info info) {
    (void)info;
    char *raw = flx_ffi_l1_summary_json();
    napi_value out = NULL;
    napi_create_string_utf8(env, raw != NULL ? raw : "{}", NAPI_AUTO_LENGTH, &out);
    flx_string_free(raw);
    return out;
}

static napi_value napi_flx_string_free(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value args[1] = { NULL };
    napi_get_cb_info(env, info, &argc, args, NULL, NULL);
    uint64_t raw = 0;
    bool lossless = false;
    napi_get_value_bigint_uint64(env, args[0], &raw, &lossless);
    flx_string_free((char *)(uintptr_t)raw);
    return NULL;
}

static napi_value napi_flx_json_buffer_free(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value args[1] = { NULL };
    napi_get_cb_info(env, info, &argc, args, NULL, NULL);
    uint64_t raw = 0;
    bool lossless = false;
    napi_get_value_bigint_uint64(env, args[0], &raw, &lossless);
    flx_json_buffer_t buf = { (char *)(uintptr_t)raw, 0, FLX_OK };
    flx_json_buffer_free(buf);
    return NULL;
}

static napi_value flx_ohos_napi_init(napi_env env, napi_value exports) {
    napi_property_descriptor desc[] = {
        { "flx_abi_version", NULL, napi_flx_abi_version, NULL, NULL, NULL, napi_default, NULL },
        { "flx_engine_create", NULL, napi_flx_engine_create, NULL, NULL, NULL, napi_default, NULL },
        { "flx_engine_destroy", NULL, napi_flx_engine_destroy, NULL, NULL, NULL, napi_default, NULL },
        { "flx_tunnel_set_protect_callback", NULL, napi_flx_tunnel_set_protect_callback, NULL, NULL, NULL, napi_default, NULL },
        { "flx_tunnel_start_with_fd", NULL, napi_flx_tunnel_start_with_fd, NULL, NULL, NULL, napi_default, NULL },
        { "flx_tunnel_stop", NULL, napi_flx_tunnel_stop, NULL, NULL, NULL, napi_default, NULL },
        { "flx_engine_handle_rpc", NULL, napi_flx_engine_handle_rpc, NULL, NULL, NULL, napi_default, NULL },
        { "flx_ffi_l1_summary_json", NULL, napi_flx_ffi_l1_summary_json, NULL, NULL, NULL, napi_default, NULL },
        { "flx_string_free", NULL, napi_flx_string_free, NULL, NULL, NULL, napi_default, NULL },
        { "flx_json_buffer_free", NULL, napi_flx_json_buffer_free, NULL, NULL, NULL, napi_default, NULL }
    };
    napi_define_properties(env, exports, sizeof(desc) / sizeof(desc[0]), desc);
    return exports;
}

static napi_module flx_ohos_module = {
    .nm_version = 1,
    .nm_flags = 0,
    .nm_filename = NULL,
    .nm_register_func = flx_ohos_napi_init,
    .nm_modname = "flx_ohos_napi",
    .nm_priv = NULL,
    .reserved = { 0 }
};

__attribute__((constructor)) void register_flx_ohos_module(void) {
    napi_module_register(&flx_ohos_module);
}
