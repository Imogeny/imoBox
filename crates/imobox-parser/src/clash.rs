use std::collections::BTreeMap;

use imobox_core::{NodeConfig, Profile, ProtocolConfig, TlsConfig, TransportConfig};
use serde_yaml::{Mapping, Value};
use uuid::Uuid;

fn get_str(m: &Mapping, key: &str) -> Option<String> {
    m.get(Value::String(key.to_string())).and_then(|v| match v {
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() { None } else { Some(t.to_string()) }
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

fn get_u16(m: &Mapping, key: &str) -> Option<u16> {
    m.get(Value::String(key.to_string())).and_then(|v| match v {
        Value::Number(n) => n.as_u64().and_then(|x| u16::try_from(x).ok()),
        Value::String(s) => s.trim().parse::<u16>().ok(),
        _ => None,
    })
}

fn get_u32(m: &Mapping, key: &str) -> Option<u32> {
    m.get(Value::String(key.to_string())).and_then(|v| match v {
        Value::Number(n) => n.as_u64().and_then(|x| u32::try_from(x).ok()),
        Value::String(s) => s
            .trim()
            .trim_end_matches("Mbps")
            .trim_end_matches("mbps")
            .trim()
            .parse::<u32>()
            .ok(),
        _ => None,
    })
}

fn get_bool(m: &Mapping, key: &str) -> bool {
    m.get(Value::String(key.to_string()))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

fn get_map<'a>(m: &'a Mapping, key: &str) -> Option<&'a Mapping> {
    m.get(Value::String(key.to_string())).and_then(|v| v.as_mapping())
}

fn get_str_list(m: &Mapping, key: &str) -> Vec<String> {
    match m.get(Value::String(key.to_string())) {
        Some(Value::Sequence(seq)) => seq
            .iter()
            .filter_map(|v| v.as_str().map(|s| s.to_string()))
            .collect(),
        Some(Value::String(s)) => vec![s.clone()],
        _ => Vec::new(),
    }
}

/// Attempts to parse a Clash / Mihomo YAML document containing a top-level `proxies:` list.
pub fn try_parse_clash_yaml(group_id: Uuid, raw: &str) -> Option<(Vec<Profile>, Vec<String>)> {
    // Fast pre-check so we don't pay YAML parsing cost on plain URI lists
    if !raw.contains("proxies:") {
        return None;
    }

    let doc: Value = serde_yaml::from_str(raw).ok()?;
    let root = doc.as_mapping()?;
    let proxies = root.get(Value::String("proxies".to_string()))?.as_sequence()?;

    let mut out = Vec::new();
    let mut warnings = Vec::new();

    for (idx, item) in proxies.iter().enumerate() {
        let Some(m) = item.as_mapping() else {
            continue;
        };
        match parse_clash_proxy(group_id, m) {
            Ok(p) => out.push(p),
            Err(e) => warnings.push(format!("Clash proxy #{}: {e}", idx + 1)),
        }
    }

    Some((out, warnings))
}

fn parse_clash_transport(m: &Mapping) -> TransportConfig {
    let network = get_str(m, "network")
        .unwrap_or_else(|| "tcp".to_string())
        .to_lowercase();

    match network.as_str() {
        "ws" => {
            let mut path = "/".to_string();
            let mut host = None;
            let mut headers = BTreeMap::new();
            let mut max_early_data = None;
            let mut early_data_header_name = None;

            if let Some(ws) = get_map(m, "ws-opts") {
                if let Some(p) = get_str(ws, "path") {
                    path = p;
                }
                if let Some(hmap) = get_map(ws, "headers") {
                    for (k, v) in hmap {
                        if let (Some(ks), Some(vs)) = (k.as_str(), v.as_str()) {
                            if ks.eq_ignore_ascii_case("host") {
                                host = Some(vs.to_string());
                            }
                            headers.insert(ks.to_string(), vs.to_string());
                        }
                    }
                }
                max_early_data = get_u32(ws, "max-early-data");
                early_data_header_name = get_str(ws, "early-data-header-name");
            }

            TransportConfig::Ws {
                path,
                host,
                headers,
                max_early_data,
                early_data_header_name,
            }
        }
        "grpc" => {
            let service_name = get_map(m, "grpc-opts")
                .and_then(|g| get_str(g, "grpc-service-name"))
                .unwrap_or_default();
            TransportConfig::Grpc {
                service_name,
                multi_mode: false,
            }
        }
        "h2" | "http" => {
            let opts = get_map(m, "h2-opts").or_else(|| get_map(m, "http-opts"));
            let path = opts
                .and_then(|o| get_str(o, "path").or_else(|| get_str_list(o, "path").into_iter().next()))
                .unwrap_or_else(|| "/".to_string());
            let host = opts.map(|o| get_str_list(o, "host")).unwrap_or_default();
            TransportConfig::Http { host, path }
        }
        _ => TransportConfig::Tcp,
    }
}

fn parse_clash_tls(m: &Mapping, default_tls: bool, server: &str) -> TlsConfig {
    let tls_enabled = if m.contains_key(Value::String("tls".to_string())) {
        get_bool(m, "tls")
    } else {
        default_tls
    };

    let sni = get_str(m, "servername")
        .or_else(|| get_str(m, "sni"))
        .unwrap_or_else(|| server.to_string());
    let fp = get_str(m, "client-fingerprint").or_else(|| get_str(m, "fingerprint"));
    let alpn = get_str_list(m, "alpn");
    let insecure = get_bool(m, "skip-cert-verify");

    if let Some(reality) = get_map(m, "reality-opts") {
        let public_key = get_str(reality, "public-key").unwrap_or_default();
        let short_id = get_str(reality, "short-id");
        return TlsConfig::Reality {
            server_name: sni,
            fingerprint: fp.or_else(|| Some("chrome".to_string())),
            public_key,
            short_id,
            spider_x: None,
        };
    }

    if tls_enabled {
        TlsConfig::Tls {
            server_name: Some(sni),
            alpn,
            fingerprint: fp,
            insecure,
        }
    } else {
        TlsConfig::None
    }
}

fn parse_clash_proxy(group_id: Uuid, m: &Mapping) -> Result<Profile, String> {
    let ptype = get_str(m, "type")
        .ok_or_else(|| "missing type".to_string())?
        .to_lowercase();
    let server = get_str(m, "server").ok_or_else(|| "missing server".to_string())?;
    let server_port = get_u16(m, "port").ok_or_else(|| "missing port".to_string())?;
    let name = get_str(m, "name").unwrap_or_else(|| format!("{ptype}-{server}:{server_port}"));

    let (protocol, transport, tls) = match ptype.as_str() {
        "vless" => {
            let uuid = get_str(m, "uuid").ok_or_else(|| "vless missing uuid".to_string())?;
            let flow = get_str(m, "flow");
            let packet_encoding = get_str(m, "packet-encoding");
            (
                ProtocolConfig::Vless {
                    uuid,
                    flow,
                    encryption: None,
                    packet_encoding,
                },
                parse_clash_transport(m),
                parse_clash_tls(m, false, &server),
            )
        }
        "vmess" => {
            let uuid = get_str(m, "uuid").ok_or_else(|| "vmess missing uuid".to_string())?;
            let alter_id = get_u16(m, "alterId").unwrap_or(0);
            let security = get_str(m, "cipher").unwrap_or_else(|| "auto".to_string());
            (
                ProtocolConfig::Vmess {
                    uuid,
                    alter_id,
                    security,
                },
                parse_clash_transport(m),
                parse_clash_tls(m, false, &server),
            )
        }
        "trojan" => {
            let password =
                get_str(m, "password").ok_or_else(|| "trojan missing password".to_string())?;
            (
                ProtocolConfig::Trojan { password },
                parse_clash_transport(m),
                parse_clash_tls(m, true, &server),
            )
        }
        "ss" => {
            let method = get_str(m, "cipher").ok_or_else(|| "ss missing cipher".to_string())?;
            let password =
                get_str(m, "password").ok_or_else(|| "ss missing password".to_string())?;
            let plugin = get_str(m, "plugin");
            (
                ProtocolConfig::Shadowsocks {
                    method,
                    password,
                    plugin,
                    plugin_opts: None,
                },
                TransportConfig::Tcp,
                TlsConfig::None,
            )
        }
        "hysteria2" => {
            let password =
                get_str(m, "password").ok_or_else(|| "hysteria2 missing password".to_string())?;
            let obfs = get_str(m, "obfs");
            let obfs_password = get_str(m, "obfs-password");
            let up_mbps = get_u32(m, "up");
            let down_mbps = get_u32(m, "down");
            let ports = get_str(m, "ports");
            (
                ProtocolConfig::Hysteria2 {
                    password,
                    obfs,
                    obfs_password,
                    up_mbps,
                    down_mbps,
                    ports,
                },
                TransportConfig::Tcp,
                parse_clash_tls(m, true, &server),
            )
        }
        "tuic" => {
            let uuid = get_str(m, "uuid").ok_or_else(|| "tuic missing uuid".to_string())?;
            let password = get_str(m, "password").unwrap_or_default();
            let congestion_control = get_str(m, "congestion-controller");
            let udp_relay_mode = get_str(m, "udp-relay-mode");
            let zero_rtt_handshake = get_bool(m, "reduce-rtt");
            (
                ProtocolConfig::Tuic {
                    uuid,
                    password,
                    congestion_control,
                    udp_relay_mode,
                    zero_rtt_handshake,
                },
                TransportConfig::Tcp,
                parse_clash_tls(m, true, &server),
            )
        }
        "socks5" => (
            ProtocolConfig::Socks {
                username: get_str(m, "username"),
                password: get_str(m, "password"),
                version: "5".to_string(),
            },
            TransportConfig::Tcp,
            TlsConfig::None,
        ),
        "http" => (
            ProtocolConfig::Http {
                username: get_str(m, "username"),
                password: get_str(m, "password"),
            },
            TransportConfig::Tcp,
            parse_clash_tls(m, false, &server),
        ),
        other => return Err(format!("unsupported Clash proxy type: {other}")),
    };

    Ok(Profile::new_node(
        group_id,
        name,
        NodeConfig {
            server,
            server_port,
            protocol,
            transport,
            tls,
        },
    ))
}
