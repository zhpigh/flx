//! V1 Open Access, Backup, Rule-Set, Subscription, Nodes, Permissions, and TUN CLI parsers.

use serde_json::Value;

use crate::args::{CliParseError, Commands};
use crate::args_parse::{no_extra_pos, req_pos, unexpected_flag};
use crate::args_table::{
    DefaultVal, TableOpts, parse_empty_rpc, parse_rpc_table, parse_rpc_table_defaults,
    parse_table_value,
};

#[inline(never)]
pub(crate) fn parse_backup_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'backup' (export|import)",
        ));
    };
    match sub.as_str() {
        "export" => parse_rpc_table(
            "backup.export",
            rest,
            "--out=path:s,--path:s,--passphrase:s",
            TableOpts {
                pos_key: Some("path"),
                req_pos: false,
                req_keys: &["path", "passphrase"],
                default_actor: true,
            },
        ),
        "import" => parse_rpc_table(
            "backup.import",
            rest,
            "--path:s,--passphrase:s",
            TableOpts {
                pos_key: Some("path"),
                req_pos: true,
                req_keys: &["passphrase"],
                default_actor: true,
            },
        ),
        other => Err(CliParseError::err(format!(
            "error: unrecognized subcommand 'backup {other}'"
        ))),
    }
}

#[inline(never)]
pub(crate) fn parse_ruleset_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'ruleset' (list|add|upsert|remove|refresh|set-geosite)",
        ));
    };
    match sub.as_str() {
        "list" => parse_empty_rpc("ruleset.list", rest),
        "add" | "upsert" => parse_rpc_table(
            "ruleset.upsert",
            rest,
            "--id:s,--name:s,--url:s,--format:s,--behavior:s",
            TableOpts {
                pos_key: Some("name"),
                req_pos: false,
                req_keys: &["name", "url"],
                default_actor: true,
            },
        ),
        "remove" => parse_rpc_table(
            "ruleset.remove",
            rest,
            "--id:s",
            TableOpts {
                pos_key: Some("id"),
                req_pos: true,
                req_keys: &[],
                default_actor: true,
            },
        ),
        "refresh" => parse_rpc_table(
            "ruleset.refresh",
            rest,
            "--id:s,--timeout-secs:u",
            TableOpts {
                pos_key: Some("id"),
                req_pos: false,
                req_keys: &[],
                default_actor: true,
            },
        ),
        "set-geosite" => parse_rpc_table(
            "ruleset.set_geosite",
            rest,
            "--url:s,--auto-update:s",
            TableOpts {
                pos_key: Some("url"),
                req_pos: false,
                req_keys: &[],
                default_actor: true,
            },
        ),
        other => Err(CliParseError::err(format!(
            "error: unrecognized subcommand 'ruleset {other}'"
        ))),
    }
}

#[inline(never)]
pub(crate) fn parse_open_access_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'open-access' (status|set|acl)",
        ));
    };
    match sub.as_str() {
        "status" => parse_empty_rpc("open_access.status", rest),
        "set" => parse_rpc_table(
            "open_access.set",
            rest,
            "--stdio=stdio_enabled:b,--http=http_enabled:b,--http-port:2,--allow-lan-circle=http_lan_circles:L,--timeout-sec:u,--global-policy:s,--global-perm=global_policy:s",
            TableOpts {
                pos_key: None,
                req_pos: false,
                req_keys: &[],
                default_actor: true,
            },
        ),
        "acl" => {
            let mut pos: Vec<String> = rest.to_vec();
            let capability = req_pos(&mut pos, "capability")?;
            let state = req_pos(&mut pos, "enabled")?;
            no_extra_pos(&pos)?;
            let enabled = parse_on_off(&state, "enabled")?;
            Ok(Commands::Rpc {
                method: "open_access.acl_set",
                params: flx_core::cjson!({
                    "capability": capability,
                    "enabled": enabled,
                    "actor_kind": "human",
                    "actor_id": "cli"
                }),
            })
        }
        other => Err(CliParseError::err(format!(
            "error: unrecognized subcommand 'open-access {other}'"
        ))),
    }
}

#[inline(never)]
pub(crate) fn parse_sub_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'sub' (list|add|upsert|refresh|remove)",
        ));
    };
    match sub.as_str() {
        "list" => parse_empty_rpc("sub.list", rest),
        "add" => parse_rpc_table(
            "sub.fetch",
            rest,
            "--url:s,--group:s,--name=group:s,--fetch-via:s,--user-agent:s",
            TableOpts {
                pos_key: Some("url"),
                req_pos: true,
                req_keys: &[],
                default_actor: true,
            },
        ),
        "upsert" => parse_rpc_table(
            "sub.upsert",
            rest,
            "--group:s,--name=group:s,--url:s,--fetch-via:s,--user-agent:s,--auto-refresh-secs:u",
            TableOpts {
                pos_key: Some("group"),
                req_pos: true,
                req_keys: &[],
                default_actor: true,
            },
        ),
        "refresh" => parse_rpc_table(
            "sub.refresh",
            rest,
            "--group:s,--id=group:s,--fetch-via:s,--user-agent:s",
            TableOpts {
                pos_key: Some("group"),
                req_pos: false,
                req_keys: &[],
                default_actor: true,
            },
        ),
        "remove" => parse_rpc_table(
            "sub.remove",
            rest,
            "--id:s,--yes=confirm:T,--dry-run:T",
            TableOpts {
                pos_key: Some("id"),
                req_pos: true,
                req_keys: &[],
                default_actor: true,
            },
        ),
        other => Err(CliParseError::err(format!(
            "error: unrecognized subcommand 'sub {other}'"
        ))),
    }
}

#[inline(never)]
pub(crate) fn parse_nodes_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return parse_empty_rpc("nodes.list", args);
    };
    match sub.as_str() {
        "list" => parse_empty_rpc("nodes.list", rest),
        "test" => parse_rpc_table(
            "nodes.test_latency",
            rest,
            "--node:s,--timeout-ms:u",
            TableOpts {
                pos_key: Some("node"),
                req_pos: false,
                req_keys: &[],
                default_actor: false,
            },
        ),
        "select" => parse_rpc_table_defaults(
            "node.select",
            rest,
            "--reason:s",
            TableOpts {
                pos_key: Some("outbound"),
                req_pos: true,
                req_keys: &[],
                default_actor: true,
            },
            &[("reason", DefaultVal::Str("cli node select"))],
        ),
        other => Err(unexpected_flag(other)),
    }
}

#[inline(never)]
pub(crate) fn parse_permissions_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return parse_empty_rpc("permissions.spec", args);
    };
    match sub.as_str() {
        "status" | "spec" => parse_empty_rpc("permissions.spec", rest),
        other => Err(unexpected_flag(other)),
    }
}

#[inline(never)]
pub(crate) fn parse_tun_command(args: &[String]) -> Result<Commands, CliParseError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliParseError::err(
            "error: missing subcommand for 'tun' (set)",
        ));
    };
    if sub != "set" {
        return Err(unexpected_flag(sub));
    }
    let mut pos: Vec<String> = rest.to_vec();
    let val = req_pos(&mut pos, "on|off")?;
    no_extra_pos(&pos)?;
    let enabled = parse_on_off(&val, "tun")?;
    Ok(Commands::Rpc {
        method: "tun.set",
        params: flx_core::cjson!({
            "enabled": enabled,
            "actor_kind": "human",
            "actor_id": "cli"
        }),
    })
}

pub(crate) fn parse_sysproxy_set(rest: &[String]) -> Result<Commands, CliParseError> {
    let mut val = parse_table_value(
        rest,
        "--reason:s",
        TableOpts {
            pos_key: Some("state"),
            req_pos: true,
            req_keys: &[],
            default_actor: true,
        },
    )?;
    let map = val.as_object_mut().expect("table returns object");
    let raw = map
        .remove("state")
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default();
    let enabled = parse_on_off(&raw, "sysproxy")?;
    map.insert("enabled".to_string(), Value::Bool(enabled));
    Ok(Commands::Rpc {
        method: "sysproxy.apply",
        params: val,
    })
}

pub(crate) fn parse_on_off(raw: &str, field: &str) -> Result<bool, CliParseError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "on" | "true" | "1" | "enable" => Ok(true),
        "off" | "false" | "0" | "disable" => Ok(false),
        _ => Err(CliParseError::err(format!(
            "error: invalid value '{raw}' for '{field}' (expected on|off)"
        ))),
    }
}
