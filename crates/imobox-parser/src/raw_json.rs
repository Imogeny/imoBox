use imobox_core::{CoreType, NodeConfig, Profile, ProtocolConfig, TlsConfig, TransportConfig};
use serde_json::Value;
use uuid::Uuid;

const SKIP_TAGS_OR_TYPES: &[&str] = &[
    "direct", "block", "dns", "freedom", "blackhole", "selector", "urltest",
];

/// Detects raw sing-box or Xray outbound JSON snippets (or full configs with `outbounds`).
pub fn try_parse_raw_json(group_id: Uuid, raw: &str) -> Option<Vec<Profile>> {
    let trimmed = raw.trim();
    if !(trimmed.starts_with('{') || trimmed.starts_with('[')) {
        return None;
    }

    let val: Value = serde_json::from_str(trimmed).ok()?;
    let mut profiles = Vec::new();

    match val {
        Value::Object(map) => {
            if let Some(Value::Array(outbounds)) = map.get("outbounds") {
                for ob in outbounds {
                    if let Some(p) = parse_single_outbound_obj(group_id, ob) {
                        profiles.push(p);
                    }
                }
            } else {
                let obj = Value::Object(map);
                if let Some(p) = parse_single_outbound_obj(group_id, &obj) {
                    profiles.push(p);
                }
            }
        }
        Value::Array(arr) => {
            for item in &arr {
                if let Some(p) = parse_single_outbound_obj(group_id, item) {
                    profiles.push(p);
                }
            }
        }
        _ => return None,
    }

    if profiles.is_empty() {
        None
    } else {
        Some(profiles)
    }
}

fn parse_single_outbound_obj(group_id: Uuid, val: &Value) -> Option<Profile> {
    let obj = val.as_object()?;

    // Sing-box outbound has `"type"` (e.g. vless, vmess, trojan, shadowsocks, hysteria2, wireguard...)
    if let Some(sb_type) = obj.get("type").and_then(|v| v.as_str()) {
        if SKIP_TAGS_OR_TYPES.contains(&sb_type.to_lowercase().as_str()) {
            return None;
        }
        let tag = obj
            .get("tag")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(sb_type)
            .to_string();
        let server = obj
            .get("server")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let server_port = obj
            .get("server_port")
            .and_then(|v| v.as_u64())
            .and_then(|n| u16::try_from(n).ok())
            .unwrap_or(0);

        return Some(Profile::new_node(
            group_id,
            tag,
            NodeConfig {
                server,
                server_port,
                protocol: ProtocolConfig::RawOutbound {
                    core: CoreType::SingBox,
                    outbound: val.clone(),
                },
                transport: TransportConfig::Tcp,
                tls: TlsConfig::None,
            },
        ));
    }

    // Xray outbound has `"protocol"` (e.g. vless, vmess, trojan, shadowsocks...)
    if let Some(xr_proto) = obj.get("protocol").and_then(|v| v.as_str()) {
        if SKIP_TAGS_OR_TYPES.contains(&xr_proto.to_lowercase().as_str()) {
            return None;
        }
        let tag = obj
            .get("tag")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(xr_proto)
            .to_string();
        let (server, server_port) = extract_xray_endpoint(val);

        return Some(Profile::new_node(
            group_id,
            tag,
            NodeConfig {
                server,
                server_port,
                protocol: ProtocolConfig::RawOutbound {
                    core: CoreType::Xray,
                    outbound: val.clone(),
                },
                transport: TransportConfig::Tcp,
                tls: TlsConfig::None,
            },
        ));
    }

    None
}

fn extract_xray_endpoint(val: &Value) -> (String, u16) {
    let settings = match val.get("settings") {
        Some(s) => s,
        None => return (String::new(), 0),
    };
    let candidate = settings
        .get("vnext")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .or_else(|| {
            settings
                .get("servers")
                .and_then(|v| v.as_array())
                .and_then(|a| a.first())
        });
    if let Some(c) = candidate {
        let addr = c
            .get("address")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let port = c
            .get("port")
            .and_then(|v| v.as_u64())
            .and_then(|n| u16::try_from(n).ok())
            .unwrap_or(0);
        return (addr, port);
    }
    (String::new(), 0)
}
