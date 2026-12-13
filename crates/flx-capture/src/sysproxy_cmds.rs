use serde::{Deserialize, Serialize};

use crate::sysproxy::{ProxyEndpoint, ProxySnapshot, unix_now_ms};

/// Target operating system for command generation and output parsing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OsPlatform {
    MacOs,
    Linux,
    Windows,
}

impl OsPlatform {
    pub const fn host() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

/// Generate platform-native commands to enable `endpoint` across macOS, Linux (`gsettings`), or Windows (`WinINet`).
pub fn enable_commands_for_platform(
    platform: OsPlatform,
    service: &str,
    ep: &ProxyEndpoint,
) -> Vec<Vec<String>> {
    let port = ep.port.to_string();
    match platform {
        OsPlatform::MacOs => {
            let mut cmds = vec![
                mac_cmd(&["-setwebproxy", service, &ep.host, &port]),
                mac_cmd(&["-setsecurewebproxy", service, &ep.host, &port]),
                mac_cmd(&["-setsocksfirewallproxy", service, &ep.host, &port]),
            ];
            cmds.push(mac_bypass_cmd(service, &ep.bypass));
            cmds
        }
        OsPlatform::Linux => {
            let ignore = format_gsettings_ignore_hosts(&ep.bypass);
            let h = quote_gs(&ep.host);
            vec![
                gset("org.gnome.system.proxy", "mode", "'manual'"),
                gset("org.gnome.system.proxy.http", "host", &h),
                gset("org.gnome.system.proxy.http", "port", &port),
                gset("org.gnome.system.proxy.https", "host", &h),
                gset("org.gnome.system.proxy.https", "port", &port),
                gset("org.gnome.system.proxy.socks", "host", &h),
                gset("org.gnome.system.proxy.socks", "port", &port),
                gset("org.gnome.system.proxy", "ignore-hosts", &ignore),
            ]
        }
        OsPlatform::Windows => {
            let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";
            let override_list = if ep.bypass.is_empty() {
                "<local>".to_string()
            } else {
                ep.bypass.join(";")
            };
            vec![
                reg_add(key, "ProxyEnable", "REG_DWORD", "1"),
                reg_add(
                    key,
                    "ProxyServer",
                    "REG_SZ",
                    &format!("{}:{}", ep.host, ep.port),
                ),
                reg_add(key, "ProxyOverride", "REG_SZ", &override_list),
            ]
        }
    }
}

/// Generate platform-native commands to restore an exact `ProxySnapshot`.
pub fn restore_commands_for_platform(
    platform: OsPlatform,
    service: &str,
    snapshot: &ProxySnapshot,
) -> Vec<Vec<String>> {
    match platform {
        OsPlatform::MacOs => {
            let mut cmds = Vec::new();
            for (set_flag, state_flag, ep) in [
                ("-setwebproxy", "-setwebproxystate", &snapshot.http),
                (
                    "-setsecurewebproxy",
                    "-setsecurewebproxystate",
                    &snapshot.https,
                ),
                (
                    "-setsocksfirewallproxy",
                    "-setsocksfirewallproxystate",
                    &snapshot.socks,
                ),
            ] {
                if let Some(ep) = ep {
                    let p = ep.port.to_string();
                    cmds.push(mac_cmd(&[set_flag, service, &ep.host, &p]));
                    cmds.push(mac_cmd(&[state_flag, service, "on"]));
                } else {
                    cmds.push(mac_cmd(&[state_flag, service, "off"]));
                }
            }
            let bypass = snapshot
                .http
                .as_ref()
                .or(snapshot.https.as_ref())
                .or(snapshot.socks.as_ref())
                .map(|e| e.bypass.as_slice())
                .unwrap_or(&[]);
            cmds.push(mac_bypass_cmd(service, bypass));
            cmds
        }
        OsPlatform::Linux => {
            if snapshot.http.is_none() && snapshot.https.is_none() && snapshot.socks.is_none() {
                return vec![gset("org.gnome.system.proxy", "mode", "'none'")];
            }
            let mut cmds = vec![gset("org.gnome.system.proxy", "mode", "'manual'")];
            for (schema, ep) in [
                ("org.gnome.system.proxy.http", &snapshot.http),
                ("org.gnome.system.proxy.https", &snapshot.https),
                ("org.gnome.system.proxy.socks", &snapshot.socks),
            ] {
                if let Some(ep) = ep {
                    cmds.push(gset(schema, "host", &quote_gs(&ep.host)));
                    cmds.push(gset(schema, "port", &ep.port.to_string()));
                }
            }
            cmds
        }
        OsPlatform::Windows => {
            let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";
            if let Some(ep) = snapshot.http.as_ref().or(snapshot.https.as_ref()) {
                let override_list = if ep.bypass.is_empty() {
                    "<local>".to_string()
                } else {
                    ep.bypass.join(";")
                };
                vec![
                    reg_add(key, "ProxyEnable", "REG_DWORD", "1"),
                    reg_add(
                        key,
                        "ProxyServer",
                        "REG_SZ",
                        &format!("{}:{}", ep.host, ep.port),
                    ),
                    reg_add(key, "ProxyOverride", "REG_SZ", &override_list),
                ]
            } else {
                vec![reg_add(key, "ProxyEnable", "REG_DWORD", "0")]
            }
        }
    }
}

/// Parse `/usr/sbin/networksetup -listallnetworkservices` stdout into active service names.
pub fn parse_macos_network_services(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty() && !line.starts_with("An asterisk") && !line.starts_with('*')
        })
        .map(String::from)
        .collect()
}

/// Parse `/usr/sbin/networksetup -get*proxy` stdout into an optional `ProxyEndpoint`.
pub fn parse_macos_proxy_output(stdout: &str, bypass: &[String]) -> Option<ProxyEndpoint> {
    let mut enabled = false;
    let mut server = String::new();
    let mut port = 0u16;
    for line in stdout.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        if key.eq_ignore_ascii_case("Enabled") {
            enabled = val.eq_ignore_ascii_case("Yes");
        } else if key.eq_ignore_ascii_case("Server") {
            server = val.to_string();
        } else if key.eq_ignore_ascii_case("Port") {
            port = val.parse::<u16>().unwrap_or(0);
        }
    }
    if enabled && !server.is_empty() && port > 0 {
        Some(ProxyEndpoint {
            host: server,
            port,
            bypass: bypass.to_vec(),
        })
    } else {
        None
    }
}

/// Parse `/usr/sbin/networksetup -getproxybypassdomains` stdout.
pub fn parse_macos_bypass_output(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("There aren't any bypass domains"))
        .map(String::from)
        .collect()
}

/// Parse Linux GNOME `gsettings` proxy fields into a `ProxySnapshot`.
#[allow(clippy::too_many_arguments)]
pub fn parse_linux_gsettings_proxy(
    mode: &str,
    http_host: &str,
    http_port: &str,
    https_host: &str,
    https_port: &str,
    socks_host: &str,
    socks_port: &str,
    ignore_hosts: &str,
) -> ProxySnapshot {
    if !strip_quotes(mode).eq_ignore_ascii_case("manual") {
        return ProxySnapshot::default();
    }
    let bypass: Vec<String> = ignore_hosts
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(strip_quotes)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    let mk = |h: &str, p: &str| {
        let host = strip_quotes(h);
        let port = p.trim().parse::<u16>().unwrap_or(0);
        if !host.is_empty() && port > 0 {
            Some(ProxyEndpoint {
                host: host.to_string(),
                port,
                bypass: bypass.clone(),
            })
        } else {
            None
        }
    };
    ProxySnapshot {
        http: mk(http_host, http_port),
        https: mk(https_host, https_port),
        socks: mk(socks_host, socks_port),
        captured_at_ms: unix_now_ms(),
    }
}

/// Parse Windows `reg query "HKCU\...\Internet Settings"` output into a `ProxySnapshot`.
pub fn parse_windows_reg_proxy(stdout: &str) -> ProxySnapshot {
    let mut enabled = false;
    let mut server = String::new();
    let mut bypass = Vec::new();
    for line in stdout.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 3 {
            continue;
        }
        let name = parts[0];
        let val = parts[2..].join(" ");
        if name.eq_ignore_ascii_case("ProxyEnable") {
            enabled = val == "0x1" || val == "1";
        } else if name.eq_ignore_ascii_case("ProxyServer") {
            server = val;
        } else if name.eq_ignore_ascii_case("ProxyOverride") {
            bypass = val
                .split(';')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect();
        }
    }
    if !enabled || server.is_empty() {
        return ProxySnapshot::default();
    }
    let mut snap = ProxySnapshot {
        captured_at_ms: unix_now_ms(),
        ..ProxySnapshot::default()
    };
    if let Some((h, p)) = split_host_port(&server) {
        let ep = ProxyEndpoint {
            host: h,
            port: p,
            bypass,
        };
        snap.http = Some(ep.clone());
        snap.https = Some(ep);
    }
    snap
}

fn mac_cmd(args: &[&str]) -> Vec<String> {
    let mut v = Vec::with_capacity(1 + args.len());
    v.push("/usr/sbin/networksetup".to_string());
    v.extend(args.iter().map(|s| (*s).to_string()));
    v
}

fn mac_bypass_cmd(service: &str, bypass: &[String]) -> Vec<String> {
    let mut cmd = mac_cmd(&["-setproxybypassdomains", service]);
    if bypass.is_empty() {
        cmd.push("Empty".into());
    } else {
        cmd.extend(bypass.iter().cloned());
    }
    cmd
}

fn gset(schema: &str, key: &str, val: &str) -> Vec<String> {
    vec![
        "gsettings".into(),
        "set".into(),
        schema.into(),
        key.into(),
        val.into(),
    ]
}

fn quote_gs(s: &str) -> String {
    format!("'{}'", s.replace('\'', ""))
}

fn format_gsettings_ignore_hosts(bypass: &[String]) -> String {
    let items: Vec<String> = bypass.iter().map(|s| quote_gs(s)).collect();
    format!("[{}]", items.join(", "))
}

fn reg_add(key: &str, val_name: &str, val_type: &str, data: &str) -> Vec<String> {
    vec![
        "reg".into(),
        "add".into(),
        key.into(),
        "/v".into(),
        val_name.into(),
        "/t".into(),
        val_type.into(),
        "/d".into(),
        data.into(),
        "/f".into(),
    ]
}

fn strip_quotes(s: &str) -> &str {
    s.trim().trim_matches('\'').trim_matches('"')
}

fn split_host_port(raw: &str) -> Option<(String, u16)> {
    let (h, p) = raw.rsplit_once(':')?;
    let port = p.trim().parse::<u16>().ok()?;
    let host = h.trim().trim_matches('[').trim_matches(']').to_string();
    if host.is_empty() || port == 0 {
        return None;
    }
    Some((host, port))
}
