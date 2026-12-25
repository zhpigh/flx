//! Standalone privilege-free Zero-VPS Mesh peer & ICMP probe runner
//! (`flxctl mesh zero-vps-peer`) for cross-subnet diagnostics & headless Android/Linux nodes.

use std::io::Write;
use std::net::Ipv4Addr;
use std::process::ExitCode;
use std::time::Duration;

use flx_core::cjson as json;
use flx_daemon::{
    run_zero_vps_ping_batch, start_standalone_zero_vps_session, zero_vps_status_to_json,
};
use flx_i18n::{LocaleCatalog, MessageKey, ResponseCode};
use flx_mesh::ZeroVpsSessionConfig;

use crate::args::ZeroVpsPeerArgs;
use crate::offline::cli_build_env;

pub(crate) async fn run_zero_vps_peer_cmd(
    args: ZeroVpsPeerArgs,
    as_json: bool,
    locale_override: Option<&str>,
) -> ExitCode {
    let catalog = LocaleCatalog::new();
    let loc_pref = locale_override.unwrap_or("system");

    let local_vip: Ipv4Addr = match args.virtual_ip.parse() {
        Ok(ip) => ip,
        Err(err) => {
            let env = cli_build_env(
                &catalog,
                loc_pref,
                ResponseCode::InvalidArgument,
                ("mesh.zero_vps_peer", MessageKey::ErrInvalidArgument),
                json!({}),
                &[("field", "virtual_ip")],
                Some(format!("invalid --virtual-ip: {err}")),
            );
            emit_line(&env, as_json);
            return ExitCode::from(2);
        }
    };

    let mut cfg = ZeroVpsSessionConfig::new(&args.node_id, local_vip, &args.circle_secret);
    if let Some(ref relay) = args.relay_url {
        cfg.relay_urls = vec![relay.clone()];
    }
    if args.disable_stun {
        cfg.stun_servers.clear();
    }
    if !args.enable_ipv6 {
        cfg.enable_ipv6 = false;
    }

    let session = match start_standalone_zero_vps_session(cfg).await {
        Ok(s) => s,
        Err(err) => {
            let env = cli_build_env(
                &catalog,
                loc_pref,
                ResponseCode::InternalError,
                ("mesh.zero_vps_peer", MessageKey::ErrInvalidArgument),
                json!({ "zero_vps_mode": true }),
                &[("field", "zero_vps_peer")],
                Some(err.to_string()),
            );
            emit_line(&env, as_json);
            return ExitCode::from(2);
        }
    };

    if let Ok(st) = session.transport_status().await {
        let ready = cli_build_env(
            &catalog,
            loc_pref,
            ResponseCode::Ok,
            ("mesh.zero_vps_peer.ready", MessageKey::StatusRunning),
            json!({ "transport": zero_vps_status_to_json(&st) }),
            &[("mode", "zero_vps_peer"), ("outbound", "zero_vps_mesh")],
            None,
        );
        emit_line(&ready, as_json);
    }

    let mut exit_code = ExitCode::SUCCESS;
    if let Some(ref target) = args.ping_target {
        if let Err(err) = session
            .wait_for_peer(target, Duration::from_millis(args.wait_peer_ms))
            .await
        {
            let env = cli_build_env(
                &catalog,
                loc_pref,
                ResponseCode::NotFound,
                ("mesh.ping", MessageKey::ErrInvalidArgument),
                json!({ "target": target, "zero_vps_mode": true }),
                &[("field", "target")],
                Some(err.to_string()),
            );
            emit_line(&env, as_json);
            exit_code = ExitCode::from(2);
        } else {
            let batch =
                run_zero_vps_ping_batch(&session, target, args.count, args.timeout_ms, 150).await;
            let ping_env = cli_build_env(
                &catalog,
                loc_pref,
                ResponseCode::Ok,
                ("mesh.ping", MessageKey::StatusRunning),
                batch.facts,
                &[("mode", "zero_vps_ping"), ("outbound", "zero_vps_mesh")],
                None,
            );
            emit_line(&ping_env, as_json);
            if batch.received == 0 {
                exit_code = ExitCode::from(2);
            }
        }
    }

    if args.serve_secs > 0 {
        tokio::time::sleep(Duration::from_secs(args.serve_secs)).await;
    }
    if let Ok(st) = session.transport_status().await {
        let fin = cli_build_env(
            &catalog,
            loc_pref,
            ResponseCode::Ok,
            ("mesh.zero_vps_peer.final", MessageKey::StatusRunning),
            json!({ "transport": zero_vps_status_to_json(&st) }),
            &[("mode", "zero_vps_peer"), ("outbound", "zero_vps_mesh")],
            None,
        );
        emit_line(&fin, as_json);
    }
    exit_code
}

fn emit_line(env: &flx_i18n::ResponseEnvelope, as_json: bool) {
    let payload = if as_json {
        flx_core::to_compact_json_string(env)
    } else {
        flx_core::to_compact_json_string(&env.facts)
    };
    println!("{}", payload.unwrap_or_else(|_| "{}".to_string()));
    let _ = std::io::stdout().flush();
}
