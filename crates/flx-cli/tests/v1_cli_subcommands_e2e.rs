//! Unit & subprocess tests for V1 `flx` CLI subcommands targeting Slice A locked RPCs
//! (`backup.*`, `ruleset.*`, `open_access.*`, `mesh.device_update`, `mesh.subnet_*`,
//! `mesh.relay_*`, `sub.*`, `nodes.*`, `mcp serve`).

use flx_cli::args::Commands;
use flx_cli::args_parse::parse_cli_args;

fn s(items: &[&str]) -> Vec<String> {
    items.iter().map(|i| (*i).to_string()).collect()
}

#[test]
fn parses_v1_backup_ruleset_and_open_access_subcommands() {
    let cli = parse_cli_args(&s(&[
        "backup",
        "export",
        "--out",
        "/tmp/my.flxbackup",
        "--passphrase",
        "hunter2",
    ]))
    .unwrap();
    let Commands::Rpc { method, params } = cli.command else {
        panic!("expected Rpc");
    };
    assert_eq!(method, "backup.export");
    assert_eq!(params["path"], "/tmp/my.flxbackup");
    assert_eq!(params["passphrase"], "hunter2");

    let cli = parse_cli_args(&s(&[
        "backup",
        "import",
        "/tmp/my.flxbackup",
        "--passphrase",
        "hunter2",
    ]))
    .unwrap();
    let Commands::Rpc { method, params } = cli.command else {
        panic!("expected Rpc");
    };
    assert_eq!(method, "backup.import");
    assert_eq!(params["path"], "/tmp/my.flxbackup");
    assert_eq!(params["passphrase"], "hunter2");

    let cli = parse_cli_args(&s(&["ruleset", "list"])).unwrap();
    assert!(matches!(
        cli.command,
        Commands::Rpc {
            method: "ruleset.list",
            ..
        }
    ));

    let cli = parse_cli_args(&s(&[
        "ruleset",
        "add",
        "ai-domains",
        "--url",
        "https://rules.example.com/ai.yaml",
        "--behavior",
        "domain",
        "--format",
        "yaml",
    ]))
    .unwrap();
    let Commands::Rpc { method, params } = cli.command else {
        panic!("expected Rpc");
    };
    assert_eq!(method, "ruleset.upsert");
    assert_eq!(params["name"], "ai-domains");
    assert_eq!(params["url"], "https://rules.example.com/ai.yaml");
    assert_eq!(params["behavior"], "domain");
    assert_eq!(params["format"], "yaml");

    let cli = parse_cli_args(&s(&["ruleset", "remove", "rs-1"])).unwrap();
    let Commands::Rpc { method, params } = cli.command else {
        panic!("expected Rpc");
    };
    assert_eq!(method, "ruleset.remove");
    assert_eq!(params["id"], "rs-1");

    let cli = parse_cli_args(&s(&["ruleset", "refresh", "--id", "rs-1"])).unwrap();
    let Commands::Rpc { method, params } = cli.command else {
        panic!("expected Rpc");
    };
    assert_eq!(method, "ruleset.refresh");
    assert_eq!(params["id"], "rs-1");

    let cli = parse_cli_args(&s(&["open-access", "status"])).unwrap();
    assert!(matches!(
        cli.command,
        Commands::Rpc {
            method: "open_access.status",
            ..
        }
    ));

    let cli = parse_cli_args(&s(&[
        "open-access",
        "set",
        "--stdio",
        "true",
        "--http",
        "true",
        "--http-port",
        "7891",
        "--allow-lan-circle",
        "work",
        "--timeout-sec",
        "45",
    ]))
    .unwrap();
    let Commands::Rpc { method, params } = cli.command else {
        panic!("expected Rpc");
    };
    assert_eq!(method, "open_access.set");
    assert_eq!(params["http_port"], 7891);
    assert_eq!(params["http_lan_circles"][0], "work");
    assert_eq!(params["timeout_sec"], 45);
}

#[test]
fn parses_v1_mesh_stealth_subnet_relay_and_mcp_serve_flags() {
    let cli = parse_cli_args(&s(&["mesh", "stealth", "on"])).unwrap();
    let Commands::Rpc { method, params } = cli.command else {
        panic!("expected Rpc");
    };
    assert_eq!(method, "mesh.device_update");
    assert_eq!(params["shields_up"], true);

    let cli = parse_cli_args(&s(&["mesh", "stealth", "off"])).unwrap();
    let Commands::Rpc { method, params } = cli.command else {
        panic!("expected Rpc");
    };
    assert_eq!(method, "mesh.device_update");
    assert_eq!(params["shields_up"], false);

    let cli = parse_cli_args(&s(&[
        "mesh",
        "subnet",
        "set",
        "192.168.50.0/24",
        "--peer",
        "p-home",
        "--action",
        "advertise",
    ]))
    .unwrap();
    let Commands::Rpc { method, params } = cli.command else {
        panic!("expected Rpc");
    };
    assert_eq!(method, "mesh.subnet_set");
    assert_eq!(params["cidr"], "192.168.50.0/24");
    assert_eq!(params["peer_id"], "p-home");
    assert_eq!(params["action"], "advertise");

    let cli = parse_cli_args(&s(&["mesh", "subnet", "list"])).unwrap();
    assert!(matches!(
        cli.command,
        Commands::Rpc {
            method: "mesh.subnet_list",
            ..
        }
    ));

    let cli = parse_cli_args(&s(&[
        "mesh",
        "relay",
        "set",
        "https://relay.example.com:443",
        "--region",
        "sg",
    ]))
    .unwrap();
    let Commands::Rpc { method, params } = cli.command else {
        panic!("expected Rpc");
    };
    assert_eq!(method, "mesh.relay_set");
    assert_eq!(params["url"], "https://relay.example.com:443");
    assert_eq!(params["region"], "sg");

    let cli = parse_cli_args(&s(&["mesh", "relay", "list"])).unwrap();
    assert!(matches!(
        cli.command,
        Commands::Rpc {
            method: "mesh.relay_list",
            ..
        }
    ));

    let cli = parse_cli_args(&s(&[
        "mcp",
        "serve",
        "--http",
        "127.0.0.1:7891",
        "--allow-lan-circle",
        "work=100.64.10.0/24",
        "--allow-lan-circle",
        "home=100.64.20.0/24",
        "--timeout-sec",
        "20",
    ]))
    .unwrap();
    let Commands::Mcp(m) = cli.command else {
        panic!("expected Mcp");
    };
    assert_eq!(m.http_listen.as_deref(), Some("127.0.0.1:7891"));
    assert_eq!(m.allow_lan_circles.len(), 2);
    assert_eq!(m.timeout_sec, 20);
}
