#!/usr/bin/env bash
set -euo pipefail

# Real end-to-end C11 compilation, static linking, and execution test for `flx-ffi`
# against the authoritative C header `packaging/ffi/flx_core.h`.

export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
export RUST_TEST_THREADS="${RUST_TEST_THREADS:-2}"

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

echo "=== Building libflx_ffi.a (flx-ffi --release staticlib with panic=unwind) ==="
cargo build --release -p flx-ffi

STATIC_LIB="$REPO_ROOT/target/release/libflx_ffi.a"
if [[ ! -f "$STATIC_LIB" ]]; then
    echo "FAIL: static library not found at $STATIC_LIB" >&2
    exit 1
fi

CC_BIN="${CC:-}"
if [[ -z "$CC_BIN" ]]; then
    if command -v clang >/dev/null 2>&1; then
        CC_BIN="clang"
    elif command -v cc >/dev/null 2>&1; then
        CC_BIN="cc"
    else
        echo "FAIL: no C11 compiler (clang/cc) found in PATH" >&2
        exit 1
    fi
fi

TMPDIR_HARNESS="$(mktemp -d)"
trap 'rm -rf "${TMPDIR_HARNESS:-}"' EXIT

cat > "$TMPDIR_HARNESS/ffi_harness.c" <<'C_EOF'
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#include "flx_core.h"

typedef struct protect_probe {
    int calls;
    int32_t last_fd;
    int32_t return_code;
} protect_probe_t;

static int32_t test_protect_cb(int32_t socket_fd, void *user_data) {
    protect_probe_t *probe = (protect_probe_t *)user_data;
    if (probe == NULL) {
        return FLX_ERR_INVALID_ARG;
    }
    probe->calls += 1;
    probe->last_fd = socket_fd;
    return probe->return_code;
}

static void assert_contains(const char *haystack, const char *needle, const char *label) {
    if (haystack == NULL || strstr(haystack, needle) == NULL) {
        fprintf(stderr, "FAIL [%s]: expected substring '%s' in:\n%s\n",
                label, needle, haystack ? haystack : "(null)");
        exit(1);
    }
}

static void assert_valid_utf8(const char *s, const char *label) {
    assert(s != NULL);
    const unsigned char *p = (const unsigned char *)s;
    while (*p != 0) {
        if (*p < 0x80u) {
            p += 1;
        } else if ((*p & 0xE0u) == 0xC0u) {
            if (*p < 0xC2u || (p[1] & 0xC0u) != 0x80u) {
                fprintf(stderr, "FAIL [%s]: invalid 2-byte UTF-8 sequence\n", label);
                exit(1);
            }
            p += 2;
        } else if ((*p & 0xF0u) == 0xE0u) {
            if ((p[1] & 0xC0u) != 0x80u || (p[2] & 0xC0u) != 0x80u) {
                fprintf(stderr, "FAIL [%s]: invalid 3-byte UTF-8 sequence\n", label);
                exit(1);
            }
            p += 3;
        } else if ((*p & 0xF8u) == 0xF0u && *p <= 0xF4u) {
            if ((p[1] & 0xC0u) != 0x80u || (p[2] & 0xC0u) != 0x80u || (p[3] & 0xC0u) != 0x80u) {
                fprintf(stderr, "FAIL [%s]: invalid 4-byte UTF-8 sequence\n", label);
                exit(1);
            }
            p += 4;
        } else {
            fprintf(stderr, "FAIL [%s]: invalid UTF-8 lead byte 0x%02x\n", label, *p);
            exit(1);
        }
    }
}

int main(void) {
    /* 1. Semantic ABI version verification */
    uint32_t ver = flx_abi_version();
    assert(ver == FLX_FFI_ABI_PACKED);
    assert((ver >> 16) == FLX_FFI_ABI_MAJOR);

    /* 1b. Read-only L1 summary C ABI: valid UTF-8 JSON, key fields, NULL & double-free safety */
    char *l1_json = flx_ffi_l1_summary_json();
    assert(l1_json != NULL);
    size_t l1_len = strlen(l1_json);
    assert(l1_len > 2u && l1_json[0] == '{' && l1_json[l1_len - 1u] == '}');
    assert_valid_utf8(l1_json, "l1_summary.utf8");
    assert_contains(l1_json, "\"schema\":\"flx.ffi.l1_summary.v1\"", "l1_summary.schema");
    assert_contains(l1_json, "\"protocol_ladder\"", "l1_summary.protocol_ladder");
    assert_contains(l1_json, "\"default_tier\":\"quic_high_throughput\"", "l1_summary.default_tier");
    assert_contains(l1_json, "\"strict_hold_supported\":true", "l1_summary.strict_hold_supported");
    assert_contains(l1_json, "\"stealth_tcp_utls\"", "l1_summary.stealth_tier");
    assert_contains(l1_json, "\"covert_tunnel\"", "l1_summary.covert_tier");
    assert_contains(l1_json, "\"fallback\"", "l1_summary.fallback_tier");
    assert_contains(l1_json, "\"pq_hybrid\"", "l1_summary.pq_hybrid");
    assert_contains(l1_json, "\"label\":\"X25519+ML-KEM-768\"", "l1_summary.pq_label");
    assert_contains(l1_json, "\"suite\":\"hybrid_x25519_ml_kem_768\"", "l1_summary.pq_suite");
    assert_contains(l1_json, "\"l1_pipes\"", "l1_summary.l1_pipes");
    assert_contains(l1_json, "\"sovereign.stream.v1\"", "l1_summary.pipe_stream");
    assert_contains(l1_json, "\"sovereign.transfer.v1\"", "l1_summary.pipe_transfer");
    assert_contains(l1_json, "\"sovereign.sync.v1\"", "l1_summary.pipe_sync");
    assert_contains(l1_json, "\"sovereign.tunnel.v1\"", "l1_summary.pipe_tunnel");
    assert_contains(l1_json, "\"l1_observability\"", "l1_summary.l1_observability");
    assert_contains(l1_json, "\"active_tunnels\":true", "l1_summary.active_tunnels");
    assert_contains(l1_json, "\"split_dns\":true", "l1_summary.split_dns");
    assert_contains(l1_json, "\"zero_fake_0ms_probe\":true", "l1_summary.zero_fake_0ms_probe");
    assert_contains(l1_json, "\"multipath_dtn\"", "l1_summary.multipath_dtn");
    assert_contains(l1_json, "\"enabled\":true", "l1_summary.multipath_dtn_enabled");
    assert_contains(l1_json, "\"roam_target_ms\":300", "l1_summary.roam_target_ms");
    assert_contains(l1_json, "\"bounded_outage_queue\":true", "l1_summary.bounded_outage_queue");
    assert_contains(l1_json, "\"capture_har\"", "l1_summary.capture_har");
    assert_contains(l1_json, "\"fail_closed_privacy_bypass\":true", "l1_summary.fail_closed_privacy_bypass");
    assert_contains(l1_json, "\"har_version\":\"1.2\"", "l1_summary.har_version");
    assert_contains(l1_json, "\"routing_5d\"", "l1_summary.routing_5d");
    assert_contains(l1_json, "\"mn_multi_exit\":true", "l1_summary.mn_multi_exit");
    assert_contains(l1_json, "\"geo_hot_reload\":true", "l1_summary.geo_hot_reload");
    assert_contains(l1_json, "\"magicdns_flx_isolated\":true", "l1_summary.magicdns_flx_isolated");
    assert_contains(l1_json, "\"anti_dpi_morph\":{\"enabled\":true,\"max_overhead_pct\":15}", "l1_summary.anti_dpi_morph");
    assert_contains(l1_json, "\"utun_self_heal\":{\"anti_loopback_tcp_udp_quic\":true,\"roam_target_ms\":300}", "l1_summary.utun_self_heal");
    assert_contains(l1_json, "\"nat_traversal\"", "l1_summary.nat_traversal");
    assert_contains(l1_json, "\"multi_stun\":true", "l1_summary.multi_stun");
    assert_contains(l1_json, "\"upnp_pcp\":true", "l1_summary.upnp_pcp");
    assert_contains(l1_json, "\"relay_zero_sec_p2p_upgrade\":true", "l1_summary.relay_zero_sec_p2p_upgrade");
    assert_contains(l1_json, "\"routing_modes\":[\"rule\",\"global\",\"direct\"]", "l1_summary.routing_modes");

    /* Verify repeated call determinism + safe double-free boundary guard */
    char *l1_json_2 = flx_ffi_l1_summary_json();
    assert(l1_json_2 != NULL);
    assert(strcmp(l1_json, l1_json_2) == 0);
    flx_string_free(l1_json);
    flx_string_free(l1_json); /* guarded double-free no-op */
    flx_string_free(l1_json_2);
    flx_string_free(l1_json_2); /* guarded double-free no-op */

    /* 2. Negative controls: NULL handles and malformed inputs MUST NOT crash */
    flx_engine_destroy(NULL);
    flx_string_free(NULL);
    flx_json_buffer_t empty_buf = { NULL, 0, FLX_OK };
    flx_json_buffer_free(empty_buf);

    assert(flx_engine_create("not valid json") == NULL);
    assert(flx_tunnel_set_protect_callback(NULL, test_protect_cb, NULL) == FLX_ERR_INVALID_ARG);
    assert(flx_tunnel_start_with_fd(NULL, (flx_tun_handle_t)3, "{}") == FLX_ERR_INVALID_ARG);
    assert(flx_tunnel_stop(NULL) == FLX_ERR_INVALID_ARG);

    flx_json_buffer_t null_rpc = flx_engine_handle_rpc(NULL, "{\"method\":\"status\"}");
    assert(null_rpc.status_code == FLX_ERR_INVALID_ARG);
    assert(null_rpc.data != NULL);
    assert_contains(null_rpc.data, "\"ok\":false", "null_engine_rpc");
    flx_json_buffer_free(null_rpc);

    /* 3. Create live embedded flx engine */
    flx_engine_t *engine = flx_engine_create("{\"confirm_ms\": 5000, \"locale\": \"en\"}");
    assert(engine != NULL);

    /* Negative control: NULL request on live engine */
    flx_json_buffer_t bad_req = flx_engine_handle_rpc(engine, NULL);
    assert(bad_req.status_code == FLX_ERR_INVALID_ARG);
    assert_contains(bad_req.data, "\"INVALID_ARGUMENT\"", "null_rpc_req");
    flx_json_buffer_free(bad_req);

    /* Negative control: oversized (> 1 MiB) C string rejected without unbounded scan */
    size_t huge_len = (1024u * 1024u) + 64u;
    char *huge = (char *)malloc(huge_len + 1u);
    assert(huge != NULL);
    memset(huge, 'a', huge_len);
    huge[huge_len] = '\0';
    assert(flx_engine_create(huge) == NULL);
    flx_json_buffer_t huge_rpc = flx_engine_handle_rpc(engine, huge);
    assert(huge_rpc.status_code == FLX_ERR_INVALID_ARG);
    assert_contains(huge_rpc.data, "\"INVALID_ARGUMENT\"", "oversized_rpc_req");
    flx_json_buffer_free(huge_rpc);
    free(huge);

    /* 4. Query `status` via JSON-RPC and verify Dual-Layer ResponseEnvelope */
    flx_json_buffer_t st1 = flx_engine_handle_rpc(
        engine,
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"status\",\"params\":{}}"
    );
    assert(st1.status_code == FLX_OK);
    assert(st1.data != NULL && st1.len == strlen(st1.data));
    assert_contains(st1.data, "\"ok\":true", "status.ok");
    assert_contains(st1.data, "\"code\":\"OK\"", "status.code");
    assert_contains(st1.data, "\"active_locale\":\"en\"", "status.locale");
    assert_contains(st1.data, "\"direction\":\"ltr\"", "status.direction");
    assert_contains(st1.data, "\"message_key\":\"status.running\"", "status.message_key");
    assert_contains(st1.data, "\"mode\":\"rule\"", "status.mode_rule");
    flx_json_buffer_free(st1);

    /* 5. Mutate mode via `mode.set` and verify updated `status` */
    flx_json_buffer_t mode_res = flx_engine_handle_rpc(
        engine,
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"mode.set\","
        "\"params\":{\"mode\":\"global\",\"actor_kind\":\"human\",\"actor_id\":\"c11-harness\"}}"
    );
    assert(mode_res.status_code == FLX_OK);
    assert_contains(mode_res.data, "\"committed\":true", "mode.set.committed");
    flx_json_buffer_free(mode_res);

    flx_json_buffer_t st2 = flx_engine_handle_rpc(
        engine,
        "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"status\",\"params\":{}}"
    );
    assert(st2.status_code == FLX_OK);
    assert_contains(st2.data, "\"mode\":\"global\"", "status.mode_global");
    flx_json_buffer_free(st2);

    /* 6. Verify 6-tier theme persistence & UntrustedExternal taint guard over FFI RPC */
    flx_json_buffer_t theme_res = flx_engine_handle_rpc(
        engine,
        "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"preferences.set\","
        "\"params\":{\"theme\":\"warm-paper\",\"actor_kind\":\"human\",\"actor_id\":\"c11-harness\"}}"
    );
    assert(theme_res.status_code == FLX_OK);
    assert_contains(theme_res.data, "\"theme\":\"warm-paper\"", "theme.warm-paper");
    flx_json_buffer_free(theme_res);

    flx_json_buffer_t taint_res = flx_engine_handle_rpc(
        engine,
        "{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"killswitch.set\","
        "\"params\":{\"armed\":false,\"actor_kind\":\"human\",\"trust\":\"untrusted_external\"}}"
    );
    assert(taint_res.status_code == FLX_ERR_UNAUTHORIZED);
    assert_contains(taint_res.data, "\"UNAUTHORIZED\"", "taint.unauthorized");
    flx_json_buffer_free(taint_res);

    /* 7. Register protect callback + start/stop tunnel handle using real POSIX pipe fd */
    int pipe_fds[2] = { -1, -1 };
    assert(pipe(pipe_fds) == 0);

    protect_probe_t probe = { 0, -1, FLX_OK };
    assert(flx_tunnel_set_protect_callback(engine, test_protect_cb, &probe) == FLX_OK);

    /* Negative control: negative fd rejected */
    assert(flx_tunnel_start_with_fd(engine, (flx_tun_handle_t)-1, "{}") == FLX_ERR_INVALID_ARG);

    /* Start tunnel with real fd -> invokes protect callback */
    int32_t start_rc = flx_tunnel_start_with_fd(
        engine,
        (flx_tun_handle_t)pipe_fds[0],
        "{\"fake_ip\":\"198.18.0.0/15\",\"mtu\":1400}"
    );
    assert(start_rc == FLX_OK);
    assert(probe.calls == 1);
    assert(probe.last_fd == (int32_t)pipe_fds[0]);

    /* Double-start returns FLX_ERR_ALREADY_RUNNING */
    assert(flx_tunnel_start_with_fd(engine, (flx_tun_handle_t)pipe_fds[0], "{}") == FLX_ERR_ALREADY_RUNNING);

    /* Stop tunnel cleanly, second stop returns FLX_ERR_NOT_READY */
    assert(flx_tunnel_stop(engine) == FLX_OK);
    assert(flx_tunnel_stop(engine) == FLX_ERR_NOT_READY);

    /* Clear protect callback and destroy engine */
    assert(flx_tunnel_set_protect_callback(engine, NULL, NULL) == FLX_OK);
    close(pipe_fds[0]);
    close(pipe_fds[1]);

    flx_engine_destroy(engine);
    printf("PASS flx-ffi C11 real link & execution harness (ABI 0x%08x, l1_summary/status/mode.set/6-theme/taint/protect/tunnel/free clean)\n", ver);
    return 0;
}
C_EOF

LINK_FLAGS=()
case "$(uname -s)" in
    Darwin)
        LINK_FLAGS=(-framework Security -framework CoreFoundation -liconv -lpthread -lm)
        ;;
    Linux)
        LINK_FLAGS=(-lpthread -ldl -lm)
        ;;
    *)
        LINK_FLAGS=(-lpthread -lm)
        ;;
esac

echo "=== Compiling & linking C11 harness with $CC_BIN ==="
"$CC_BIN" -std=c11 -Wall -Wextra -Werror \
    -I"$REPO_ROOT/packaging/ffi" \
    "$TMPDIR_HARNESS/ffi_harness.c" \
    "$STATIC_LIB" \
    "${LINK_FLAGS[@]}" \
    -o "$TMPDIR_HARNESS/ffi_harness"

echo "=== Running C11 FFI harness ==="
"$TMPDIR_HARNESS/ffi_harness"
