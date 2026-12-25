//! Local 0600 Unix Domain Socket control plane with capability token auth and JSON-RPC 2.0.

mod capture_http;
pub mod capture_proxy;
pub mod capture_replay;
pub mod client;
pub mod conn_tracker;
pub mod feedback_relay;
pub mod feedback_state;
pub mod geo_fetch;
pub mod handlers;
mod handlers_feedback;
mod handlers_feedback_aux;
mod handlers_intent;
mod handlers_mode;
mod handlers_nearby;
mod handlers_ops;
mod handlers_pair;
mod handlers_rules_app;
mod handlers_rules_draft;
mod handlers_rules_test;
mod handlers_sub;
mod handlers_sub_remove;
mod handlers_sub_upsert;
mod handlers_transfer;
mod handlers_util;
mod handlers_v1_backup;
mod handlers_v1_mesh;
pub mod handlers_v1_mesh_route;
mod handlers_v1_mesh_subnet;
mod handlers_v1_nodes;
mod handlers_v1_open_access;
mod handlers_v1_router;
mod handlers_v1_rulesets;
mod handlers_wave10;
mod handlers_wave11;
mod handlers_wave12;
mod handlers_wave13;
mod handlers_wave16;
mod handlers_wave18_fw_geo;
mod handlers_wave18_mesh;
mod handlers_wave18_pair;
mod handlers_wave18_sub_share;
mod handlers_wave2;
mod handlers_wave22_diag;
pub mod handlers_wave31_circle_group;
mod handlers_wave31_group;
mod handlers_wave39_ladder;
pub mod handlers_wave46_brain;
mod handlers_wave5;
mod handlers_wave54_config;
mod handlers_wave55_tunnel;
mod handlers_wave59_sync;
mod handlers_wave6;
mod handlers_wave60;
mod handlers_wave63_transfer;
mod handlers_wave65_stream;
mod handlers_wave66_sovereign;
mod handlers_wave73_dns;
mod handlers_wave73_dns_eval;
mod handlers_wave73_stream;
mod handlers_wave74_ops;
mod handlers_wave79_exit_failover;
mod handlers_wave8;
mod handlers_wave81_mesh_path;
pub mod handlers_wave81_mesh_path_state;
mod handlers_wave81_mesh_probe;
mod handlers_wave83_l1;
mod handlers_wave84_capture;
mod handlers_wave89b_auto_evolve;
mod handlers_wave90_diag;
mod handlers_web_share;
mod handlers_wifi_guard;
mod handlers_zero_vps_mesh;
pub mod http_fetch;
pub mod iceberg_state;
pub mod latency;
pub mod link_core;
pub mod protocol;
pub mod provider_fetch;
pub mod roam;
pub mod runtime;
mod runtime_helpers;
pub mod server;
mod server_conn;
mod server_ipc_win;
pub mod server_uds;
mod server_uds_paths;
pub mod stream_pipe;
mod sub_fetch;
mod sub_fetch_opts;
mod sub_parse;
pub mod sub_scheduler;
pub mod sync_pipe;
pub mod transfer_pipe;
pub mod transfer_runtime;
pub mod tunnel;
pub mod utun_selfheal;
pub mod v1_state;
pub mod wave18_state;
pub mod web_share;
mod web_share_http;
pub mod web_share_ui;
pub mod zero_vps_mesh;

pub use capture_proxy::CaptureProxyHandle;
pub use capture_replay::{
    DEFAULT_REPLAY_TIMEOUT_MS, MAX_REPLAY_TIMEOUT_MS, MIN_REPLAY_TIMEOUT_MS, ReplayResult,
};
pub use client::DaemonClient;
pub use conn_tracker::{
    ConnFlowMeta, ConnListFilter, ConnListPage, ConnOpenSpec, ConnRecord, ConnState,
    ConnStateFilter, ConnStatsSnapshot, ConnTracker, DEFAULT_CONN_LIST_LIMIT, LiveConnGuard,
    MAX_ACTIVE_CONNS, MAX_CONN_HOST_LEN, MAX_CONN_LIST_LIMIT, MAX_HISTORY_CONNS, OutboundConnStats,
    TimelineConnView, TimelineCounts, TimelineGroupView, TimelineSnapshot,
    sanitize_conn_host_lossy, validate_conn_host,
};
pub use feedback_relay::RelaySubmitOutcome;
pub use feedback_state::FeedbackRuntime;
pub use geo_fetch::{bootstrap_or_update_geo_pack, spawn_geo_auto_update_loop};
pub use handlers::{dispatch_rpc, dispatch_rpc_with_runtime};
pub use handlers_v1_mesh_route::{build_runtime_mesh_route_plan, sync_mesh_subnets_to_pipeline};
pub use handlers_wave12::NetworkRecoverReport;
pub use handlers_wave13::PrivacyPostureSnapshot;
pub use handlers_wave31_circle_group::Wave31State;
pub use handlers_wave46_brain::BrainRuntimeState;
pub use handlers_wave81_mesh_path_state::{
    MAX_TRACKED_MESH_PATHS, MeshPathTracker, PeerPathRecord, mesh_upgrade_session_id,
};
pub use http_fetch::{FetchedHttpBytes, fetch_bytes_hardened};
pub use iceberg_state::{IcebergRuntimeState, TunWorkerState, sync_iceberg_to_runtime};
pub use latency::{
    MAX_LATENCY_CONCURRENCY, NodeLatencyResult, probe_nodes_latency, probe_nodes_latency_core,
    probe_nodes_latency_handshake_with_resolver, probe_nodes_latency_with_resolver,
    probe_nodes_latency_with_transport,
};
pub use protocol::{CapabilityToken, RpcRequest, RpcResponse};
pub use provider_fetch::{
    FetchedProxyProvider, FetchedRuleProvider, MAX_PROVIDER_BODY_BYTES,
    fetch_and_cache_proxy_provider, fetch_and_cache_rule_provider,
};
pub use roam::{
    DEFAULT_PROBE_TIMEOUT_MS, DEFAULT_ROAM_DEBOUNCE_MS, MAX_PROBE_TIMEOUT_MS, MIN_PROBE_TIMEOUT_MS,
    RoamCoordinator, RoamReason, RoamReport, RoamRequest, RoamStatusSnapshot,
};
pub use runtime::{DaemonRuntime, SelectiveDisconnectReport};
pub use server::{
    DaemonConfig, DaemonError, DaemonHandle, start_daemon, start_daemon_with_limits,
    start_daemon_with_sysproxy_driver,
};
pub use server_ipc_win::{
    WINDOWS_DEFAULT_PIPE_PATH, is_windows_named_pipe_path, windows_pipe_name_for_path,
};
pub use server_uds::{
    DEFAULT_MAX_UDS_CONNECTIONS, DEFAULT_MAX_UDS_FRAME_BYTES, DEFAULT_UDS_READ_TIMEOUT,
    DEFAULT_UDS_WRITE_TIMEOUT, UdsServerLimits, default_client_runtime_dir,
    default_client_runtime_dir_from, default_client_socket_and_token, default_runtime_dir,
    default_runtime_dir_from, default_socket_path, default_token_file,
};
pub use stream_pipe::{
    CongestionState, DEFAULT_BITRATE_KBPS, DEFAULT_CONTROL_MAX_AGE_MS, DEFAULT_FEC_MAX_AGE_MS,
    DEFAULT_FEEDBACK_WINDOW_MS, DEFAULT_REALTIME_MAX_AGE_MS, DEFAULT_STREAM_PROBE_COUNT,
    DEFAULT_STREAM_PROBE_TIMEOUT_MS, DEFAULT_STREAM_RECV_LIMIT, DEFAULT_STREAM_STATUS_LIMIT,
    DEFAULT_STREAM_TTL_SECS, FecEncodedShard, FecRecoverShardInput, LAN_DIRECT_MAX_RTT_MS,
    LaneDeliveryModes, LaneDepths, MAX_ACTIVE_STREAMS, MAX_BITRATE_KBPS, MAX_FEC_BLOCKS,
    MAX_FEC_FRAME_BYTES, MAX_FEC_REDUNDANCY_BPS, MAX_FEC_SHARDS_PER_BLOCK,
    MAX_FEEDBACK_ACKED_BYTES, MAX_FEEDBACK_JITTER_MS, MAX_FEEDBACK_RTT_MS, MAX_FEEDBACK_WINDOW_MS,
    MAX_FRAME_MAX_AGE_MS, MAX_FRAMES_PER_LANE, MAX_HISTORY_STREAMS, MAX_LOSS_RATE_BPS,
    MAX_STREAM_B64_LEN, MAX_STREAM_PAYLOAD_BYTES, MAX_STREAM_PROBE_COUNT,
    MAX_STREAM_PROBE_TIMEOUT_MS, MAX_STREAM_RECV_LIMIT, MAX_STREAM_STATUS_LIMIT,
    MAX_STREAM_TTL_SECS, MIN_BITRATE_KBPS, MIN_STREAM_PROBE_TIMEOUT_MS, OpaqueStreamPayload,
    SCHEMA_SOVEREIGN_STREAM_V1, StreamAbrSnapshot, StreamActivePath, StreamCloseReceipt,
    StreamDirection, StreamFecEncodeInput, StreamFecEncodeReceipt, StreamFecRecoverInput,
    StreamFecRecoverReceipt, StreamFeedbackInput, StreamFeedbackReceipt, StreamFrameMacFields,
    StreamFrameView, StreamGlobalStatus, StreamLane, StreamOpenInput, StreamPathState,
    StreamPipeManager, StreamProbeInput, StreamProbeReceipt, StreamRecvPage, StreamRecvQuery,
    StreamSendInput, StreamSendReceipt, StreamSessionView, StreamState, StreamStatusQuery,
    StreamStatusResult, StreamTransportMode, WFQ_HIGH_BURST_LIMIT, clamp_frame_deadline_ms,
    clamp_stream_expires_at_ms, compute_stream_frame_mac_input, generate_stream_id,
    run_stream_udp_probe, sign_stream_frame_mac, validate_close_reason, validate_max_age_ms,
    validate_owner_app, validate_stream_id, validate_stream_ttl, verify_stream_frame_mac,
};
pub use sub_fetch::resolve_subscription_ips_with_resolver;
pub use sub_scheduler::{
    DEFAULT_SUB_SCHEDULE_INTERVAL_SECS, MAX_SCHEDULED_SUBS, MAX_SUB_SCHEDULE_INTERVAL_SECS,
    MIN_SUB_SCHEDULE_INTERVAL_SECS, SUB_BACKOFF_BASE_SECS, SUB_BACKOFF_MAX_SECS, SubScheduleView,
    SubScheduler, SubSchedulerStatusView, SubTickItemOutcome, SubTickItemResult, SubTickReport,
    compute_backoff_secs,
};
pub use sync_pipe::{
    DEFAULT_RECV_LIMIT, DEFAULT_SYNC_TTL_SECS, EnvelopeMacFields, MAX_PENDING_PER_TOPIC,
    MAX_RECV_LIMIT, MAX_SYNC_B64_LEN, MAX_SYNC_PAYLOAD_BYTES, MAX_SYNC_TTL_SECS, MAX_TOPICS,
    OpaqueCiphertext, RemoteSyncEnvelope, SCHEMA_SOVEREIGN_SYNC_V1, SyncAckInput, SyncAckReceipt,
    SyncEnvelopeView, SyncOutboxPacket, SyncPipeManager, SyncRecvPage, SyncRecvQuery,
    SyncSendInput, SyncSendReceipt, SyncStatusSnapshot, SyncTopicStatus, TargetPeer,
    compute_envelope_mac_input, decode_strict_base64, encode_standard_base64,
};
pub use transfer_pipe::{
    ChunkMacFields, DEFAULT_PIPE_CHUNK_BYTES, DEFAULT_TRANSFER_LIST_LIMIT,
    DEFAULT_TRANSFER_TTL_SECS, InspectedSourceFile, MAX_ACTIVE_TRANSFERS, MAX_CHUNKS_PER_TRANSFER,
    MAX_CONCURRENT_CHUNKS_PER_SESSION, MAX_HISTORY_TRANSFERS, MAX_PIPE_CHUNK_B64_LEN,
    MAX_PIPE_CHUNK_BYTES, MAX_TRANSFER_FILE_BYTES, MAX_TRANSFER_LIST_LIMIT, MAX_TRANSFER_TTL_SECS,
    MIN_PIPE_CHUNK_BYTES, MissingChunkRange, OBJECT_STREAM_MAX_INFLIGHT_CHUNKS, OfferMacFields,
    PipeTransferState, PreparedDestPaths, SCHEMA_SOVEREIGN_TRANSFER_V1, TransferAcceptInput,
    TransferAcceptReceipt, TransferCancelReceipt, TransferChunkInput, TransferChunkReceipt,
    TransferListFilter, TransferListPage, TransferOfferInput, TransferPipeManager,
    TransferSessionView, clamp_expires_at_ms, compute_chunk_mac_input, compute_missing_ranges,
    compute_offer_mac_input, decode_chunk_b64, decode_mac_hex, inspect_source_file,
    max_inflight_chunks_for_qos, sha256_hex, sign_chunk_mac, sign_offer_mac,
    validate_safe_basename, validate_sha256_hex, validate_transfer_geometry,
    validate_transfer_id_slug, validate_transfer_ttl,
};
pub use transfer_runtime::{MAX_TRACKED_TRANSFERS, TrackedTransfer, TransferRuntime};
pub use tunnel::{
    DEFAULT_DB_KEEPALIVE_SECS, DEFAULT_DB_MAX_IDLE_SECS, DEFAULT_TUNNEL_TTL_SECS, MAX_TUNNEL_HOPS,
    MAX_TUNNEL_KEEPALIVE_SECS, MAX_TUNNEL_MAX_IDLE_SECS, MAX_TUNNEL_TTL_SECS, MAX_TUNNELS,
    MIN_TUNNEL_KEEPALIVE_SECS, MIN_TUNNEL_MAX_IDLE_SECS, TunnelInfo, TunnelManager,
    TunnelOpenRequest, TunnelVia,
};
pub use utun_selfheal::{UtunSelfHealCoordinator, UtunSelfHealOutcome};
pub use v1_state::V1State;
pub use wave18_state::Wave18State;
pub use web_share::{
    DEFAULT_WEB_SHARE_IDLE_SECS, MAX_WEB_SHARE_CONNS, MAX_WEB_SHARE_CONNS_PER_IP,
    MAX_WEB_SHARE_IDLE_SECS, MAX_WEB_SHARE_PIN_ATTEMPTS, WebShareCreated, WebShareHandle,
    WebShareMode, WebShareStatusView,
};
pub use web_share_ui::{MAX_WEB_SHARE_HTML_BYTES, WEB_SHARE_HTML};
pub use zero_vps_mesh::{
    ZeroVpsMeshManager, ZeroVpsPingBatchReport, run_zero_vps_ping_batch,
    start_standalone_zero_vps_session, zero_vps_status_to_json,
};
