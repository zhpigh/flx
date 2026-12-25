//! Compact CLI parser for `flxctl stream open|send|recv|close|status|feedback|fec-*|probe`
//! (Wave 65 / Wave 71 `sovereign.stream.v1` 4-lane low-latency real-time stream pipe).

use flx_daemon::{MAX_STREAM_B64_LEN, MAX_STREAM_PAYLOAD_BYTES};

use crate::args::{CliParseError, Commands};
use crate::args_parse::unexpected_flag;
use crate::args_table::{TableOpts, parse_blob_rpc, parse_rpc_table};

const OPEN_SPECS: &str = "--peer=peer_id:s,--peer-id:s,--circle=circle_id:s,--circle-id:s,--id=stream_id:s,--stream-id:s,--owner-app:s,--ttl=ttl_secs:u,--ttl-secs:u,--expires-at-ms:u,--require-online:B,--transport-mode:s,--fec-enabled:b";

const SEND_SPECS: &str = "--id=stream_id:s,--stream-id:s,--lane:s,--seq:u,--payload-file=__blob_file:s,--stdin=__blob_stdin:T,--payload-b64=__blob_inline:s,--raw=__blob_raw:T,--circle-mac:s,--sender-peer=sender_peer_id:s,--sender-peer-id:s,--max-age-ms:u,--expires-at-ms:u,--direction:s";

const RECV_SPECS: &str = "--id=stream_id:s,--stream-id:s,--lane:s,--limit:u";

const CLOSE_SPECS: &str = "--id=stream_id:s,--stream-id:s,--reason:s";

const STATUS_SPECS: &str =
    "--id=stream_id:s,--stream-id:s,--circle=circle_id:s,--circle-id:s,--limit:u";

const FEEDBACK_SPECS: &str = "--id=stream_id:s,--stream-id:s,--rtt-ms:3,--jitter-ms:3,--loss-rate-bps:2,--acked-bytes:u,--window-ms:3,--probed-path:s,--path=probed_path:s,--lan-available:b,--p2p-available:b";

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
