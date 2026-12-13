/*
 * SPDX-License-Identifier: Apache-2.0
 *
 * HarmonyOS OHOS N-API C11 bridge binding `FlxNativeNapi.d.ts` to `packaging/ffi/flx_core.h`.
 */

#include <napi/native_api.h>
#include <stdint.h>
#include <stdlib.h>
#include "../../../../../../packaging/ffi/flx_core.h"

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
    flx_engine_destroy((flx_engine_t *)(uintptr_t)raw);
    return NULL;
}

static napi_value napi_flx_tunnel_set_protect_callback(napi_env env, napi_callback_info info) {
    size_t argc = 2;
    napi_value args[2] = { NULL, NULL };
    napi_get_cb_info(env, info, &argc, args, NULL, NULL);

    uint64_t raw = 0;
    bool lossless = false;
    napi_get_value_bigint_uint64(env, args[0], &raw, &lossless);
    int32_t rc = flx_tunnel_set_protect_callback((flx_engine_t *)(uintptr_t)raw, NULL, NULL);

    napi_value out = NULL;
    napi_create_int32(env, rc, &out);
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
    int32_t rc = flx_tunnel_start_with_fd((flx_engine_t *)(uintptr_t)raw, tun_fd, cfg);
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
    int32_t rc = flx_tunnel_stop((flx_engine_t *)(uintptr_t)raw);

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
