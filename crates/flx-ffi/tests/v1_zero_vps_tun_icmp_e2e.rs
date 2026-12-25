//! Real `flx-ffi` + Unix TUN fd + Android-style `protect_cb` + Zero-VPS Mesh ICMP E2E test.

#![cfg(unix)]

use std::ffi::{CStr, CString, c_void};
use std::net::Ipv4Addr;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixDatagram;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use flx_capture::{build_ipv4_icmp_echo, parse_ipv4_icmp_echo};
use flx_ffi::{
    FLX_OK, flx_engine_create, flx_engine_destroy, flx_engine_handle_rpc, flx_string_free,
    flx_tunnel_set_protect_callback, flx_tunnel_start_with_fd, flx_tunnel_stop,
};
use flx_mesh::{LocalMqttTestBroker, ZeroVpsMeshSession, ZeroVpsSessionConfig};
use serde_json::{Value, json};

static PROTECT_CALLS: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn test_protect_cb(_fd: i32, _user_data: *mut c_void) -> i32 {
    PROTECT_CALLS.fetch_add(1, Ordering::SeqCst);
    FLX_OK
}

fn call_rpc(engine: *mut flx_ffi::FlxEngine, req: &Value) -> Value {
    let c_req = CString::new(req.to_string()).expect("cstring");
    // SAFETY: `engine` and `c_req` are valid pointers for this FFI call.
    let buf = unsafe { flx_engine_handle_rpc(engine, c_req.as_ptr()) };
    assert_eq!(buf.status_code, FLX_OK, "ffi rpc failed for {req}");
    assert!(!buf.data.is_null());
    // SAFETY: `buf.data` is a valid NUL-terminated UTF-8 C string allocated by `flx_engine_handle_rpc`.
    let txt = unsafe { CStr::from_ptr(buf.data) }
        .to_str()
        .expect("utf8")
        .to_string();
    // SAFETY: `buf.data` was allocated by `flx_engine_handle_rpc` and freed once here.
    unsafe { flx_string_free(buf.data) };
    serde_json::from_str(&txt).expect("parse rpc json")
}

#[test]
fn ffi_tun_fd_forwards_icmp_over_zero_vps_mesh_with_socket_protect() {
    PROTECT_CALLS.store(0, Ordering::SeqCst);
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("tokio rt");

    let (broker, remote_peer) = rt.block_on(async {
        let broker = LocalMqttTestBroker::start().await.expect("start broker");
        let mut cfg = ZeroVpsSessionConfig::new(
            "remote-mac-peer",
            Ipv4Addr::new(100, 64, 42, 2),
            "ffi-tun-zero-vps-secret",
        );
        cfg.relay_urls = vec![broker.url()];
        cfg.stun_servers.clear();
        cfg.enable_ipv6 = false;
        cfg.bind_v4_override = Some("127.0.0.1:0".parse().unwrap());
        let peer = ZeroVpsMeshSession::start(cfg).await.expect("start remote");
        (broker, peer)
    });

    let cfg_c = CString::new(r#"{"mode":"rule"}"#).expect("cfg");
    // SAFETY: `cfg_c` is a valid NUL-terminated C string.
    let engine = unsafe { flx_engine_create(cfg_c.as_ptr()) };
    assert!(!engine.is_null());

    // SAFETY: `engine` is a live handle and `test_protect_cb` is a static C callback.
    assert_eq!(
        unsafe {
            flx_tunnel_set_protect_callback(engine, Some(test_protect_cb), std::ptr::null_mut())
        },
        FLX_OK
    );

    let (tun_app, tun_kernel) = UnixDatagram::pair().expect("socketpair");
    tun_kernel
        .set_read_timeout(Some(Duration::from_secs(4)))
        .expect("set timeout");
    let tun_cfg = CString::new(
        r#"{"mode":"rule","mtu":1400,"utun_pi_header":false,"zero_vps_mesh":true,"local_mesh_ipv4":"100.64.42.1"}"#,
    )
    .expect("tun cfg");
    // SAFETY: `engine`, `tun_app`, and `tun_cfg` are valid for the duration of the call.
    assert_eq!(
        unsafe { flx_tunnel_start_with_fd(engine, tun_app.as_raw_fd() as isize, tun_cfg.as_ptr()) },
        FLX_OK
    );

    // Start Zero-VPS Mesh session inside the FFI engine (must call protect_cb on UDP/TCP sockets!)
    let before_start_protects = PROTECT_CALLS.load(Ordering::SeqCst);
    let started = call_rpc(
        engine,
        &json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "mesh.zero_vps_start",
            "params": {
                "actor_kind": "human",
                "actor_id": "android-vpn",
                "circle_secret": "ffi-tun-zero-vps-secret",
                "node_id": "android-oppo-vpn",
                "virtual_ip": "100.64.42.1",
                "relay_url": broker.url(),
                "disable_stun": true,
                "enable_ipv6": false
            }
        }),
    );
    assert_eq!(started["ok"], json!(true), "start failed: {started}");
    assert!(
        PROTECT_CALLS.load(Ordering::SeqCst) > before_start_protects,
        "VpnService.protect callback must protect outbound Zero-VPS UDP/TCP sockets"
    );

    // Wait for remote peer discovery
    rt.block_on(async {
        remote_peer
            .wait_for_peer("100.64.42.1", Duration::from_secs(3))
            .await
            .expect("remote discovers android ffi peer");
        tokio::time::sleep(Duration::from_millis(200)).await;
    });

    // Inject raw IPv4 ICMP Echo Request into TUN fd -> must come back as valid Echo Reply!
    let req_pkt = build_ipv4_icmp_echo(
        Ipv4Addr::new(100, 64, 42, 1),
        Ipv4Addr::new(100, 64, 42, 2),
        8,
        0x5151,
        1,
        64,
        b"android-tun-zero-vps-icmp",
    );
    tun_kernel.send(&req_pkt).expect("send icmp into tun");

    let mut rx = [0u8; 2048];
    let n = tun_kernel.recv(&mut rx).expect("recv icmp reply from tun");
    let reply = parse_ipv4_icmp_echo(&rx[..n]).expect("parse icmp reply");
    assert!(reply.is_echo_reply());
    assert!(reply.checksums_valid());
    assert_eq!(reply.src_ip, Ipv4Addr::new(100, 64, 42, 2));
    assert_eq!(reply.dst_ip, Ipv4Addr::new(100, 64, 42, 1));
    assert_eq!(reply.identifier, 0x5151);
    assert_eq!(reply.sequence, 1);
    assert_eq!(reply.payload, b"android-tun-zero-vps-icmp");

    // SAFETY: `engine` is a valid live handle destroyed cleanly once.
    unsafe {
        assert_eq!(flx_tunnel_stop(engine), FLX_OK);
        flx_engine_destroy(engine);
    }
    drop(remote_peer);
    drop(broker);
}
