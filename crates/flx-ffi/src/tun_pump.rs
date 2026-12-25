//! Real background TUN/FFI packet read/write pump bridging a platform-supplied
//! `flx_tun_handle_t` (Unix fd / Windows handle) into `flx-capture`'s `TunPacketPipeline`.

#[cfg(unix)]
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(unix)]
use std::time::Duration;

#[cfg(unix)]
use flx_capture::{L3TunnelKind, TunPumpDecision};
use flx_capture::{TunPacketPipeline, TunPumpConfig, TunPumpStats};
use flx_core::RoutingEngine;
use flx_daemon::DaemonRuntime;
#[cfg(unix)]
use flx_daemon::ZeroVpsMeshManager;
use tokio::runtime::Handle as TokioHandle;

#[cfg(unix)]
use crate::engine::FLX_ERR_TUN_FAILED;
use crate::engine::{FLX_ERR_INVALID_ARG, ProtectFn};
#[cfg(unix)]
use crate::tun_mesh_icmp::{
    forward_mesh_icmp_over_udp, forward_mesh_icmp_over_zero_vps, forward_udp_datagram,
};
use crate::tun_mesh_icmp::{parse_mesh_icmp_udp_target, sync_runtime_mesh_to_pipeline};

#[cfg(unix)]
mod unix_io {
    use std::ffi::{c_int, c_short, c_void};

    pub const POLLIN: c_short = 0x0001;
    pub const POLLERR: c_short = 0x0008;
    pub const POLLHUP: c_short = 0x0010;
    pub const POLLNVAL: c_short = 0x0020;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct PollFd {
        pub fd: c_int,
        pub events: c_short,
        pub revents: c_short,
    }

    unsafe extern "C" {
        pub fn dup(fd: c_int) -> c_int;
        pub fn pipe(fds: *mut c_int) -> c_int;
        pub fn poll(fds: *mut PollFd, nfds: usize, timeout: c_int) -> c_int;
        pub fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
        pub fn write(fd: c_int, buf: *const c_void, count: usize) -> isize;
        pub fn close(fd: c_int) -> c_int;
    }

    pub fn dup_fd(fd: c_int) -> Result<c_int, i32> {
        // SAFETY: `dup` is a standard POSIX syscall; invalid fds safely return `-1`.
        let duplicated = unsafe { dup(fd) };
        if duplicated < 0 {
            Err(-1)
        } else {
            Ok(duplicated)
        }
    }

    pub fn create_wake_pipe() -> Result<(c_int, c_int), i32> {
        let mut fds = [-1 as c_int; 2];
        // SAFETY: `fds` points to a valid 2-element `c_int` array writable by POSIX `pipe`.
        if unsafe { pipe(fds.as_mut_ptr()) } != 0 {
            return Err(-1);
        }
        Ok((fds[0], fds[1]))
    }

    pub fn close_fd(fd: c_int) {
        if fd >= 0 {
            // SAFETY: Caller passes an owned fd created by `dup` or `pipe` exactly once.
            unsafe {
                let _ = close(fd);
            }
        }
    }

    pub fn write_frame(fd: c_int, frame: &[u8]) -> isize {
        if frame.is_empty() {
            return 0;
        }
        // SAFETY: `frame` points to `frame.len()` valid readable bytes for the duration of `write`.
        unsafe { write(fd, frame.as_ptr().cast::<c_void>(), frame.len()) }
    }

    pub fn read_frame(fd: c_int, buf: &mut [u8]) -> isize {
        // SAFETY: `buf` points to `buf.len()` valid writable bytes for the duration of `read`.
        unsafe { read(fd, buf.as_mut_ptr().cast::<c_void>(), buf.len()) }
    }
}

/// Active background TUN packet pump handle.
#[derive(Debug)]
pub struct TunFdPump {
    stop_flag: Arc<AtomicBool>,
    stats: Arc<Mutex<TunPumpStats>>,
    #[cfg(unix)]
    wake_wr_fd: std::ffi::c_int,
    #[cfg(unix)]
    join_handle: Option<std::thread::JoinHandle<()>>,
    #[cfg(not(unix))]
    _tun_handle: isize,
}

impl TunFdPump {
    /// Start pumping raw L3 packets on `tun_handle` using `flx-capture::TunPacketPipeline`.
    pub fn start(
        tun_handle: isize,
        config_json: &str,
        runtime: &DaemonRuntime,
        protect_cb: Option<ProtectFn>,
        protect_user_data: usize,
        tokio_handle: Option<TokioHandle>,
    ) -> Result<Self, i32> {
        let pump_cfg =
            TunPumpConfig::from_json_str(config_json).map_err(|_| FLX_ERR_INVALID_ARG)?;
        let mesh_icmp_udp_target = parse_mesh_icmp_udp_target(config_json)?;
        let routing = RoutingEngine::compile(&[], &pump_cfg.primary_outbound);
        let mut pipeline =
            TunPacketPipeline::new(pump_cfg.clone(), runtime.kill_switch.clone(), routing);
        sync_runtime_mesh_to_pipeline(
            runtime,
            tokio_handle.as_ref(),
            pump_cfg.local_mesh_ipv4,
            &pump_cfg.mesh_subnets,
            &mut pipeline,
        );
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stats = Arc::new(Mutex::new(TunPumpStats::default()));

        #[cfg(unix)]
        {
            let raw_fd = i32::try_from(tun_handle).map_err(|_| FLX_ERR_INVALID_ARG)?;
            if raw_fd < 0 {
                return Err(FLX_ERR_INVALID_ARG);
            }
            // Per `flx_core.h` contract #4: dup internally so caller retains fd ownership.
            let dup_fd = unix_io::dup_fd(raw_fd).map_err(|_| FLX_ERR_TUN_FAILED)?;
            let (wake_rd, wake_wr) = match unix_io::create_wake_pipe() {
                Ok(pair) => pair,
                Err(_) => {
                    unix_io::close_fd(dup_fd);
                    return Err(FLX_ERR_TUN_FAILED);
                }
            };
            let stop_clone = Arc::clone(&stop_flag);
            let stats_clone = Arc::clone(&stats);
            let zero_vps_clone = Arc::clone(&runtime.zero_vps_mesh);
            let timeout = Duration::from_millis(pump_cfg.udp_timeout_ms);
            let join_handle = std::thread::Builder::new()
                .name("flx-tun-pump".to_string())
                .spawn(move || {
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        run_unix_pump_loop(
                            dup_fd,
                            wake_rd,
                            stop_clone,
                            stats_clone,
                            pipeline,
                            protect_cb,
                            protect_user_data,
                            tokio_handle,
                            timeout,
                            mesh_icmp_udp_target,
                            zero_vps_clone,
                        );
                    }));
                    unix_io::close_fd(dup_fd);
                    unix_io::close_fd(wake_rd);
                })
                .map_err(|_| {
                    unix_io::close_fd(dup_fd);
                    unix_io::close_fd(wake_rd);
                    unix_io::close_fd(wake_wr);
                    FLX_ERR_TUN_FAILED
                })?;

            Ok(Self {
                stop_flag,
                stats,
                wake_wr_fd: wake_wr,
                join_handle: Some(join_handle),
            })
        }

        #[cfg(not(unix))]
        {
            let _ = (
                pipeline,
                protect_cb,
                protect_user_data,
                tokio_handle,
                mesh_icmp_udp_target,
            );
            Ok(Self {
                stop_flag,
                stats,
                _tun_handle: tun_handle,
            })
        }
    }

    /// Snapshot current packet counters.
    pub fn stats(&self) -> TunPumpStats {
        self.stats
            .lock()
            .map(|g| *g)
            .unwrap_or_else(|p| *p.into_inner())
    }

    /// Signal stop, wake `poll()`, join the pump thread cleanly, and close internal fds.
    pub fn stop(mut self) {
        self.stop_in_place();
    }

    fn stop_in_place(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        #[cfg(unix)]
        {
            if self.wake_wr_fd >= 0 {
                let _ = unix_io::write_frame(self.wake_wr_fd, &[1u8]);
            }
            if let Some(handle) = self.join_handle.take() {
                let _ = handle.join();
            }
            if self.wake_wr_fd >= 0 {
                unix_io::close_fd(self.wake_wr_fd);
                self.wake_wr_fd = -1;
            }
        }
    }
}

impl Drop for TunFdPump {
    fn drop(&mut self) {
        self.stop_in_place();
    }
}

#[cfg(unix)]
#[allow(clippy::too_many_arguments)]
fn run_unix_pump_loop(
    tun_fd: std::ffi::c_int,
    wake_rd_fd: std::ffi::c_int,
    stop_flag: Arc<AtomicBool>,
    stats_out: Arc<Mutex<TunPumpStats>>,
    mut pipeline: TunPacketPipeline,
    protect_cb: Option<ProtectFn>,
    protect_user_data: usize,
    tokio_handle: Option<TokioHandle>,
    udp_timeout: Duration,
    mesh_icmp_udp_target: Option<SocketAddr>,
    zero_vps_mesh: Arc<ZeroVpsMeshManager>,
) {
    let mut buf = vec![0u8; usize::from(pipeline.config.mtu).max(2048) + 64];

    while !stop_flag.load(Ordering::SeqCst) {
        let mut fds = [
            unix_io::PollFd {
                fd: tun_fd,
                events: unix_io::POLLIN,
                revents: 0,
            },
            unix_io::PollFd {
                fd: wake_rd_fd,
                events: unix_io::POLLIN,
                revents: 0,
            },
        ];
        // SAFETY: `fds` points to a valid 2-element array of `PollFd`.
        let ready = unsafe { unix_io::poll(fds.as_mut_ptr(), fds.len(), 250) };
        if stop_flag.load(Ordering::SeqCst) {
            break;
        }
        if ready < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }
        if ready == 0 {
            continue;
        }
        if (fds[1].revents & unix_io::POLLIN) != 0
            || (fds[0].revents & (unix_io::POLLNVAL | unix_io::POLLERR)) != 0
        {
            break;
        }
        if (fds[0].revents & unix_io::POLLIN) != 0 {
            let n = unix_io::read_frame(tun_fd, &mut buf);
            if n <= 0 {
                if n < 0
                    && matches!(
                        std::io::Error::last_os_error().kind(),
                        std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock
                    )
                {
                    continue;
                }
                break;
            }
            match pipeline.process_raw_frame(&buf[..n as usize]) {
                TunPumpDecision::ReplyFrame(resp) => {
                    let _ = unix_io::write_frame(tun_fd, &resp);
                }
                TunPumpDecision::ForwardUdp {
                    src,
                    dst,
                    target,
                    payload,
                    utun_pi,
                } => {
                    if let Some(ref handle) = tokio_handle
                        && let Some(reply_frame) = handle.block_on(forward_udp_datagram(
                            src,
                            dst,
                            target,
                            &payload,
                            utun_pi,
                            udp_timeout,
                            protect_cb,
                            protect_user_data,
                        ))
                    {
                        pipeline.stats.packets_tx = pipeline.stats.packets_tx.saturating_add(1);
                        let _ = unix_io::write_frame(tun_fd, &reply_frame);
                    }
                }
                TunPumpDecision::L3FastPath {
                    tunnel_kind: L3TunnelKind::Mesh,
                    raw_packet,
                    utun_pi,
                    ..
                } => {
                    if let Some(handle) = tokio_handle.as_ref() {
                        let reply = handle.block_on(forward_mesh_icmp_over_zero_vps(
                            &zero_vps_mesh,
                            &raw_packet,
                            utun_pi,
                            udp_timeout,
                        ));
                        let reply = match reply {
                            Some(frame) => Some(frame),
                            None => match mesh_icmp_udp_target {
                                Some(target) => handle.block_on(forward_mesh_icmp_over_udp(
                                    &raw_packet,
                                    target,
                                    utun_pi,
                                    udp_timeout,
                                    protect_cb,
                                    protect_user_data,
                                )),
                                None => None,
                            },
                        };
                        if let Some(reply_frame) = reply {
                            pipeline.stats.packets_tx = pipeline.stats.packets_tx.saturating_add(1);
                            let _ = unix_io::write_frame(tun_fd, &reply_frame);
                        }
                    }
                }
                TunPumpDecision::L3FastPath { .. }
                | TunPumpDecision::NoReply
                | TunPumpDecision::Dropped => {}
            }
            if let Ok(mut g) = stats_out.lock() {
                *g = pipeline.stats;
            }
        } else if (fds[0].revents & unix_io::POLLHUP) != 0 {
            break;
        }
    }
    if let Ok(mut g) = stats_out.lock() {
        *g = pipeline.stats;
    }
}
