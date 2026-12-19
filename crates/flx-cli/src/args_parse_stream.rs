//! Compact CLI parser for `flxctl stream open|send|recv|close|status|feedback|fec-*|probe`
//! (Wave 65 / Wave 71 `sovereign.stream.v1` 4-lane low-latency real-time stream pipe).

use flx_daemon::{MAX_STREAM_B64_LEN, MAX_STREAM_PAYLOAD_BYTES};

use crate::args::{CliParseError, Commands};
use crate::args_parse::unexpected_flag;
use crate::args_table::{FlagKind, FlagSpec, TableOpts, parse_blob_rpc, parse_rpc_table};

const OPEN_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--peer", "peer_id", FlagKind::Str),
    FlagSpec::new("--peer-id", "peer_id", FlagKind::Str),
    FlagSpec::new("--circle", "circle_id", FlagKind::Str),
    FlagSpec::new("--circle-id", "circle_id", FlagKind::Str),
    FlagSpec::new("--id", "stream_id", FlagKind::Str),
    FlagSpec::new("--stream-id", "stream_id", FlagKind::Str),
    FlagSpec::new("--owner-app", "owner_app", FlagKind::Str),
    FlagSpec::new("--ttl", "ttl_secs", FlagKind::U64),
    FlagSpec::new("--ttl-secs", "ttl_secs", FlagKind::U64),
    FlagSpec::new("--expires-at-ms", "expires_at_ms", FlagKind::U64),
    FlagSpec::new("--require-online", "require_online", FlagKind::BoolOptTrue),
    FlagSpec::new("--transport-mode", "transport_mode", FlagKind::Str),
    FlagSpec::new("--fec-enabled", "fec_enabled", FlagKind::Bool),
];

const SEND_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--id", "stream_id", FlagKind::Str),
    FlagSpec::new("--stream-id", "stream_id", FlagKind::Str),
    FlagSpec::new("--lane", "lane", FlagKind::Str),
    FlagSpec::new("--seq", "seq", FlagKind::U64),
    FlagSpec::new("--payload-file", "__blob_file", FlagKind::Str),
    FlagSpec::new("--stdin", "__blob_stdin", FlagKind::ConstBool(true)),
    FlagSpec::new("--payload-b64", "__blob_inline", FlagKind::Str),
    FlagSpec::new("--raw", "__blob_raw", FlagKind::ConstBool(true)),
    FlagSpec::new("--circle-mac", "circle_mac", FlagKind::Str),
    FlagSpec::new("--sender-peer", "sender_peer_id", FlagKind::Str),
    FlagSpec::new("--sender-peer-id", "sender_peer_id", FlagKind::Str),
    FlagSpec::new("--max-age-ms", "max_age_ms", FlagKind::U64),
    FlagSpec::new("--expires-at-ms", "expires_at_ms", FlagKind::U64),
    FlagSpec::new("--direction", "direction", FlagKind::Str),
];

const RECV_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--id", "stream_id", FlagKind::Str),
    FlagSpec::new("--stream-id", "stream_id", FlagKind::Str),
    FlagSpec::new("--lane", "lane", FlagKind::Str),
    FlagSpec::new("--limit", "limit", FlagKind::U64),
];

const CLOSE_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--id", "stream_id", FlagKind::Str),
    FlagSpec::new("--stream-id", "stream_id", FlagKind::Str),
    FlagSpec::new("--reason", "reason", FlagKind::Str),
];

const STATUS_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--id", "stream_id", FlagKind::Str),
    FlagSpec::new("--stream-id", "stream_id", FlagKind::Str),
    FlagSpec::new("--circle", "circle_id", FlagKind::Str),
    FlagSpec::new("--circle-id", "circle_id", FlagKind::Str),
    FlagSpec::new("--limit", "limit", FlagKind::U64),
];

const FEEDBACK_SPECS: &[FlagSpec] = &[
    FlagSpec::new("--id", "stream_id", FlagKind::Str),
    FlagSpec::new("--stream-id", "stream_id", FlagKind::Str),
    FlagSpec::new("--rtt-ms", "rtt_ms", FlagKind::U32),
    FlagSpec::new("--jitter-ms", "jitter_ms", FlagKind::U32),
    FlagSpec::new("--loss-rate-bps", "loss_rate_bps", FlagKind::U16),
    FlagSpec::new("--acked-bytes", "acked_bytes", FlagKind::U64),
    FlagSpec::new("--window-ms", "window_ms", FlagKind::U32),
    FlagSpec::new("--probed-path", "probed_path", FlagKind::Str),
    FlagSpec::new("--path", "probed_path", FlagKind::Str),
    FlagSpec::new("--lan-available", "lan_available", FlagKind::Bool),
    FlagSpec::new("--p2p-available", "p2p_available", FlagKind::Bool),
];

#[inline(never)]
pub(crate) fn parse_stream_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'stream' (open|send|recv|close|status|feedback)",
        ));
    };
    match sub.as_str() {
        "open" => parse_rpc_table(
            "stream.open",
            rest,
            OPEN_SPECS,
            TableOpts {
                pos_key: Some("peer_id"),
                req_pos: true,
                req_keys: &[],
                default_actor: true,
            },
        ),
        "send" => parse_blob_rpc(
            "stream.send",
            "payload_b64",
            rest,
            SEND_SPECS,
            TableOpts {
                pos_key: Some("stream_id"),
                req_pos: true,
                req_keys: &["lane", "seq"],
                default_actor: true,
            },
            (MAX_STREAM_PAYLOAD_BYTES, MAX_STREAM_B64_LEN + 64, false),
        ),
        "recv" => parse_rpc_table(
            "stream.recv",
            rest,
            RECV_SPECS,
            TableOpts {
                pos_key: Some("stream_id"),
                req_pos: true,
                ..TableOpts::EMPTY
            },
        ),
        "close" => parse_rpc_table(
            "stream.close",
            rest,
            CLOSE_SPECS,
            TableOpts {
                pos_key: Some("stream_id"),
                req_pos: true,
                req_keys: &[],
                default_actor: true,
            },
        ),
        "status" => parse_rpc_table(
            "stream.status",
            rest,
            STATUS_SPECS,
            TableOpts {
                pos_key: Some("stream_id"),
                ..TableOpts::EMPTY
            },
        ),
        "feedback" => parse_rpc_table(
            "stream.feedback",
            rest,
            FEEDBACK_SPECS,
            TableOpts {
                pos_key: Some("stream_id"),
                req_pos: true,
                req_keys: &["rtt_ms", "loss_rate_bps"],
                default_actor: true,
            },
        ),
        "fec-encode" => crate::args_parse_stream_w73::parse_fec_encode(rest),
        "fec-recover" => crate::args_parse_stream_w73::parse_fec_recover(rest),
        "probe" => crate::args_parse_stream_w73::parse_probe(rest),
        other => Err(unexpected_flag(other)),
    }
}
