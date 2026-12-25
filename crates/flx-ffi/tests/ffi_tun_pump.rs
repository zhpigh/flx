//! Real Unix `socketpair` packet roundtrip tests for `flx-ffi`'s `flx_tunnel_start_with_fd`
//! and `flx_tunnel_stop` background TUN packet pump.

#[cfg(unix)]
mod unix_tests {
    use std::ffi::{CString, c_int, c_void};
    use std::net::{Ipv4Addr, UdpSocket};
    use std::os::fd::AsRawFd;
    use std::os::unix::net::UnixDatagram;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use flx_capture::{
        DEFAULT_ICMP_TTL, IpProtocol, build_icmp_echo_reply_from_request,
        build_ipv4_icmp_echo_request, build_ipv4_udp_packet, parse_ipv4_icmp_echo, parse_l3_packet,
        strip_utun_pi_header, verify_ipv4_header_checksum, verify_ipv4_icmp_checksums,
        wrap_utun_pi_header,
    };
    use flx_ffi::{
        FLX_ERR_NOT_READY, FLX_OK, flx_engine_create, flx_engine_destroy, flx_engine_handle_rpc,
        flx_json_buffer_free, flx_tunnel_set_protect_callback, flx_tunnel_start_with_fd,
        flx_tunnel_stop,
    };

    fn build_dns_a_query(txid: u16, domain: &str) -> Vec<u8> {
        let mut msg = Vec::new();
        msg.extend_from_slice(&txid.to_be_bytes());
        msg.extend_from_slice(&[0x01, 0x00]); // RD=1
        msg.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT=1
        msg.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        for label in domain.split('.') {
            msg.push(label.len() as u8);
            msg.extend_from_slice(label.as_bytes());
        }
        msg.push(0);
        msg.extend_from_slice(&1u16.to_be_bytes()); // QTYPE=A
        msg.extend_from_slice(&1u16.to_be_bytes()); // QCLASS=IN
        msg
    }

    unsafe extern "C" fn counting_protect_cb(_fd: c_int, user_data: *mut c_void) -> c_int {
        if !user_data.is_null() {
            // SAFETY: Caller passes a valid `&AtomicUsize` pointer alive for the test duration.
            let counter = unsafe { &*(user_data as *const AtomicUsize) };
            counter.fetch_add(1, Ordering::SeqCst);
        }
        FLX_OK
    }

    #[test]
    fn ffi_socketpair_ipv4_dns_and_utun_pi_roundtrip_and_clean_stop() {
        let (tun_side, peer_side) = UnixDatagram::pair().expect("UnixDatagram::pair");
        peer_side
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();

        let eng_cfg = CString::new(r#"{"locale":"en"}"#).unwrap();
        // SAFETY: Valid NUL-terminated C string.
        let engine = unsafe { flx_engine_create(eng_cfg.as_ptr()) };
        assert!(!engine.is_null());

        let tun_cfg = CString::new(r#"{"fake_ip":"198.18.0.0/15","mtu":1400}"#).unwrap();
        // SAFETY: `engine` is valid and `tun_side` is an open Unix datagram socketpair fd.
        let rc = unsafe {
            flx_tunnel_start_with_fd(engine, tun_side.as_raw_fd() as isize, tun_cfg.as_ptr())
        };
        assert_eq!(rc, FLX_OK);

        // 1. Send raw IPv4 UDP DNS A-record query -> receive checksum-valid Fake-IP DNS reply
        let dns_query = build_dns_a_query(0x4242, "api.example.com");
        let ipv4_pkt = build_ipv4_udp_packet(
            Ipv4Addr::new(10, 0, 0, 2),
            Ipv4Addr::new(198, 18, 0, 2),
            54321,
            53,
            64,
            &dns_query,
        );
        peer_side.send(&ipv4_pkt).expect("send ipv4 dns query");

        let mut rx_buf = [0u8; 2048];
        let n = peer_side.recv(&mut rx_buf).expect("recv ipv4 dns reply");
        let reply = &rx_buf[..n];
        assert!(verify_ipv4_header_checksum(&reply[..20]));
        let parsed = parse_l3_packet(reply).expect("valid IPv4 reply");
        assert_eq!(parsed.proto, IpProtocol::Udp);
        assert_eq!(parsed.src_ip, Ipv4Addr::new(198, 18, 0, 2));
        assert_eq!(parsed.dst_ip, Ipv4Addr::new(10, 0, 0, 2));
        assert_eq!(parsed.src_port, Some(53));
        assert_eq!(parsed.dst_port, Some(54321));
        // DNS TXID matches, QR=1, ANCOUNT=1, answer IP in 198.18.0.0/15
        assert_eq!(&parsed.payload[0..2], &[0x42, 0x42]);
        assert_eq!(parsed.payload[2] & 0x80, 0x80);
        let ans_ip = &parsed.payload[parsed.payload.len() - 4..];
        assert_eq!(ans_ip[0], 198);
        assert!(ans_ip[1] == 18 || ans_ip[1] == 19);

        // 2. Send macOS/iOS 4-byte utun PI-framed IPv4 DNS query -> receive PI-framed reply
        let dns_query2 = build_dns_a_query(0x7777, "mesh.example.org");
        let ipv4_pkt2 = build_ipv4_udp_packet(
            Ipv4Addr::new(10, 0, 0, 2),
            Ipv4Addr::new(198, 18, 0, 2),
            54322,
            53,
            64,
            &dns_query2,
        );
        let utun_frame = wrap_utun_pi_header(Some([0, 0, 0, 2]), ipv4_pkt2);
        peer_side.send(&utun_frame).expect("send utun pi frame");

        let n2 = peer_side.recv(&mut rx_buf).expect("recv utun pi reply");
        let (pi, l3) = strip_utun_pi_header(&rx_buf[..n2]);
        assert_eq!(pi, Some([0, 0, 0, 2]));
        let parsed2 = parse_l3_packet(l3).expect("valid inner ipv4 reply");
        assert_eq!(&parsed2.payload[0..2], &[0x77, 0x77]);

        // Verify live stats recorded both RX and TX frames
        // SAFETY: `engine` is valid and alive.
        let stats = unsafe { (&*engine).tunnel_pump_stats() }.expect("active stats");
        assert!(stats.packets_rx >= 2);
        assert!(stats.packets_tx >= 2);
        assert!(stats.dns_packets >= 2);

        // 3. Clean stop & verify second stop returns NOT_READY (zero thread leak)
        // SAFETY: `engine` is valid.
        assert_eq!(unsafe { flx_tunnel_stop(engine) }, FLX_OK);
        // SAFETY: `engine` is valid.
        assert_eq!(unsafe { flx_tunnel_stop(engine) }, FLX_ERR_NOT_READY);
        // SAFETY: `engine` is valid and exclusively owned here.
        unsafe { flx_engine_destroy(engine) };
    }

    #[test]
    fn ffi_socketpair_real_udp_forward_roundtrip_invokes_protect_callback() {
        // Real local UDP echo responder
        let echo_sock = UdpSocket::bind("127.0.0.1:0").expect("bind udp echo");
        let echo_addr = echo_sock.local_addr().unwrap();
        echo_sock
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let echo_thread = std::thread::spawn(move || {
            let mut b = [0u8; 1024];
            if let Ok((n, from)) = echo_sock.recv_from(&mut b) {
                let mut reply = b"echo:".to_vec();
                reply.extend_from_slice(&b[..n]);
                let _ = echo_sock.send_to(&reply, from);
            }
        });

        let (tun_side, peer_side) = UnixDatagram::pair().expect("UnixDatagram::pair");
        peer_side
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();

        let eng_cfg = CString::new("{}").unwrap();
        // SAFETY: Valid NUL-terminated JSON string.
        let engine = unsafe { flx_engine_create(eng_cfg.as_ptr()) };
        assert!(!engine.is_null());

        let protect_calls = AtomicUsize::new(0);
        // SAFETY: `protect_calls` outlives the tunnel session.
        let cb_rc = unsafe {
            flx_tunnel_set_protect_callback(
                engine,
                Some(counting_protect_cb),
                (&protect_calls as *const AtomicUsize).cast_mut().cast(),
            )
        };
        assert_eq!(cb_rc, FLX_OK);

        let tun_cfg = CString::new(format!(
            r#"{{"mtu":1500,"udp_forward_target":"{echo_addr}"}}"#
        ))
        .unwrap();
        // SAFETY: Valid engine and socketpair fd.
        assert_eq!(
            unsafe {
                flx_tunnel_start_with_fd(engine, tun_side.as_raw_fd() as isize, tun_cfg.as_ptr())
            },
            FLX_OK
        );

        let udp_pkt = build_ipv4_udp_packet(
            Ipv4Addr::new(10, 8, 0, 2),
            Ipv4Addr::new(1, 1, 1, 1),
            40001,
            9999,
            64,
            b"flx-tun-ping",
        );
        peer_side.send(&udp_pkt).expect("send udp packet");

        let mut rx_buf = [0u8; 2048];
        let n = peer_side.recv(&mut rx_buf).expect("recv udp echo reply");
        let parsed = parse_l3_packet(&rx_buf[..n]).expect("parse udp reply");
        assert_eq!(parsed.proto, IpProtocol::Udp);
        assert_eq!(parsed.src_ip, Ipv4Addr::new(1, 1, 1, 1));
        assert_eq!(parsed.dst_ip, Ipv4Addr::new(10, 8, 0, 2));
        assert_eq!(parsed.src_port, Some(9999));
        assert_eq!(parsed.dst_port, Some(40001));
        assert_eq!(parsed.payload, b"echo:flx-tun-ping");

        // protect_cb invoked for initial tun_fd AND for outbound UdpSocket
        assert!(protect_calls.load(Ordering::SeqCst) >= 2);

        // SAFETY: Stop before clearing protect_cb and destroying engine.
        assert_eq!(unsafe { flx_tunnel_stop(engine) }, FLX_OK);
        // SAFETY: Clear callback before `protect_calls` drops.
        assert_eq!(
            unsafe { flx_tunnel_set_protect_callback(engine, None, std::ptr::null_mut()) },
            FLX_OK
        );
        // SAFETY: Engine exclusively owned.
        unsafe { flx_engine_destroy(engine) };
        let _ = echo_thread.join();
    }

    #[test]
    fn ffi_socketpair_mesh_icmp_self_vip_and_approved_subnet_udp_tunnel_roundtrip() {
        // Real local UDP responder emulating a remote Mesh ICMP peer / Subnet Router
        let icmp_udp = UdpSocket::bind("127.0.0.1:0").expect("bind mesh icmp udp");
        let icmp_udp_addr = icmp_udp.local_addr().unwrap();
        icmp_udp
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let responder = std::thread::spawn(move || {
            let mut buf = [0u8; 2048];
            for _ in 0..2 {
                if let Ok((n, from)) = icmp_udp.recv_from(&mut buf)
                    && let Some(reply) =
                        build_icmp_echo_reply_from_request(&buf[..n], DEFAULT_ICMP_TTL)
                {
                    let _ = icmp_udp.send_to(&reply, from);
                }
            }
        });

        let (tun_side, peer_side) = UnixDatagram::pair().expect("UnixDatagram::pair");
        peer_side
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();

        let eng_cfg = CString::new(r#"{"locale":"en"}"#).unwrap();
        // SAFETY: Valid NUL-terminated JSON string.
        let engine = unsafe { flx_engine_create(eng_cfg.as_ptr()) };
        assert!(!engine.is_null());

        // Advertise and approve remote physical subnet 192.168.55.0/24 via live JSON-RPC
        let adv_req = CString::new(
            r#"{"jsonrpc":"2.0","id":1,"method":"mesh.subnet_set","params":{"actor_kind":"human","actor_id":"test","gateway_peer_id":"peer-mac","gateway_virtual_ip":"100.64.2.5","cidr":"192.168.55.0/24","metric":10}}"#,
        )
        .unwrap();
        let app_req = CString::new(
            r#"{"jsonrpc":"2.0","id":2,"method":"mesh.subnet_approve","params":{"actor_kind":"human","actor_id":"test","gateway_peer_id":"peer-mac","cidr":"192.168.55.0/24","approve":true}}"#,
        )
        .unwrap();
        // SAFETY: Valid engine and NUL-terminated JSON-RPC requests.
        unsafe {
            let b1 = flx_engine_handle_rpc(engine, adv_req.as_ptr());
            assert_eq!(b1.status_code, FLX_OK);
            flx_json_buffer_free(b1);
            let b2 = flx_engine_handle_rpc(engine, app_req.as_ptr());
            assert_eq!(b2.status_code, FLX_OK);
            flx_json_buffer_free(b2);
        }

        let protect_calls = AtomicUsize::new(0);
        // SAFETY: `protect_calls` outlives the tunnel session.
        assert_eq!(
            unsafe {
                flx_tunnel_set_protect_callback(
                    engine,
                    Some(counting_protect_cb),
                    (&protect_calls as *const AtomicUsize).cast_mut().cast(),
                )
            },
            FLX_OK
        );

        // Android VpnService-equivalent config: raw IPv4 TUN (utun_pi_header=false), explicit local_mesh_ipv4
        let tun_cfg = CString::new(format!(
            r#"{{"mode":"rule","mtu":1400,"utun_pi_header":false,"local_mesh_ipv4":"100.64.9.9","mesh_icmp_udp_target":"{icmp_udp_addr}"}}"#
        ))
        .unwrap();
        // SAFETY: Valid engine and socketpair fd.
        assert_eq!(
            unsafe {
                flx_tunnel_start_with_fd(engine, tun_side.as_raw_fd() as isize, tun_cfg.as_ptr())
            },
            FLX_OK
        );

        let mut rx = [0u8; 2048];
        // 1. Self-VIP ICMP Echo Request (100.64.9.9) -> immediate local authentic Echo Reply
        let self_req = build_ipv4_icmp_echo_request(
            Ipv4Addr::new(100, 64, 2, 5),
            Ipv4Addr::new(100, 64, 9, 9),
            0x4101,
            1,
            64,
            b"android-self-vip",
        );
        peer_side.send(&self_req).expect("send self vip icmp");
        let n1 = peer_side.recv(&mut rx).expect("recv self vip reply");
        assert!(verify_ipv4_icmp_checksums(&rx[..n1]));
        let r1 = parse_ipv4_icmp_echo(&rx[..n1]).expect("parse self reply");
        assert!(r1.is_echo_reply());
        assert_eq!(r1.src_ip, Ipv4Addr::new(100, 64, 9, 9));
        assert_eq!(r1.dst_ip, Ipv4Addr::new(100, 64, 2, 5));
        assert_eq!(r1.identifier, 0x4101);
        assert_eq!(r1.sequence, 1);
        assert_eq!(r1.payload, b"android-self-vip");

        // 2. Remote Mesh peer VIP (100.64.2.5) -> forwarded over protected UDP socket
        let peer_req = build_ipv4_icmp_echo_request(
            Ipv4Addr::new(100, 64, 9, 9),
            Ipv4Addr::new(100, 64, 2, 5),
            0x4102,
            2,
            64,
            b"android-peer-vip",
        );
        peer_side.send(&peer_req).expect("send peer vip icmp");
        let n2 = peer_side.recv(&mut rx).expect("recv peer vip reply");
        let r2 = parse_ipv4_icmp_echo(&rx[..n2]).expect("parse peer reply");
        assert!(r2.is_echo_reply() && r2.checksums_valid());
        assert_eq!(r2.src_ip, Ipv4Addr::new(100, 64, 2, 5));
        assert_eq!(r2.dst_ip, Ipv4Addr::new(100, 64, 9, 9));
        assert_eq!(r2.payload, b"android-peer-vip");

        // 3. RPC-approved remote subnet (192.168.55.10) -> synced from DaemonRuntime & forwarded
        let lan_req = build_ipv4_icmp_echo_request(
            Ipv4Addr::new(100, 64, 9, 9),
            Ipv4Addr::new(192, 168, 55, 10),
            0x4103,
            3,
            64,
            b"android-remote-lan",
        );
        peer_side.send(&lan_req).expect("send remote lan icmp");
        let n3 = peer_side.recv(&mut rx).expect("recv remote lan reply");
        let r3 = parse_ipv4_icmp_echo(&rx[..n3]).expect("parse lan reply");
        assert!(r3.is_echo_reply() && r3.checksums_valid());
        assert_eq!(r3.src_ip, Ipv4Addr::new(192, 168, 55, 10));
        assert_eq!(r3.dst_ip, Ipv4Addr::new(100, 64, 9, 9));
        assert_eq!(r3.payload, b"android-remote-lan");

        // SAFETY: `engine` is alive.
        let stats = unsafe { (&*engine).tunnel_pump_stats() }.expect("active stats");
        assert_eq!(stats.icmp_packets, 3);
        assert!(stats.l3_fast_path >= 2);
        assert!(stats.packets_tx >= 3);
        // protect_cb invoked for initial tun_fd + 2 outbound mesh ICMP UDP sockets
        assert!(protect_calls.load(Ordering::SeqCst) >= 3);

        // SAFETY: Stop tunnel before clearing callback and destroying engine.
        assert_eq!(unsafe { flx_tunnel_stop(engine) }, FLX_OK);
        assert_eq!(
            unsafe { flx_tunnel_set_protect_callback(engine, None, std::ptr::null_mut()) },
            FLX_OK
        );
        unsafe { flx_engine_destroy(engine) };
        let _ = responder.join();
    }
}
