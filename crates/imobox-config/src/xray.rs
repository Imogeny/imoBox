use std::path::Path;

use imobox_core::{
    AppSettings, NodeConfig, ProtocolConfig, RoutingMode, TlsConfig, TransportConfig,
};
use serde_json::{json, Map, Value};

use crate::ConfigError;

/// Builds an Xray-core outbound JSON object from a unified `NodeConfig`.
/// Uses modern `streamSettings.sockopt.dialerProxy` for native same-core chaining.
pub fn build_outbound(
    tag: &str,
    node: &NodeConfig,
    dialer_proxy: Option<&str>,
) -> Result<Value, ConfigError> {
    if let ProtocolConfig::RawOutbound { core, outbound } = &node.protocol {
        if *core != imobox_core::CoreType::Xray {
            return Err(ConfigError::UnsupportedProtocol {
                core: "xray",
                detail: "raw sing-box outbound cannot be compiled into Xray".to_string(),
            });
        }
        let mut cloned = outbound.clone();
        if let Some(obj) = cloned.as_object_mut() {
            obj.insert("tag".to_string(), json!(tag));
            if let Some(dp) = dialer_proxy {
                inject_dialer_proxy(obj, dp);
            }
        }
        return Ok(cloned);
    }

    let (protocol, settings) = match &node.protocol {
        ProtocolConfig::Vless {
            uuid,
            flow,
            encryption,
            ..
        } => {
            let mut user = Map::new();
            user.insert("id".into(), json!(uuid));
            user.insert(
                "encryption".into(),
                json!(encryption.as_deref().filter(|s| !s.is_empty()).unwrap_or("none")),
            );
            if let Some(f) = flow.as_deref().filter(|s| !s.is_empty()) {
                user.insert("flow".into(), json!(f));
            }
            (
                "vless",
                json!({
                    "vnext": [{
                        "address": node.server,
                        "port": node.server_port,
                        "users": [Value::Object(user)]
                    }]
                }),
            )
        }
        ProtocolConfig::Vmess {
            uuid,
            alter_id,
            security,
        } => (
            "vmess",
            json!({
                "vnext": [{
                    "address": node.server,
                    "port": node.server_port,
                    "users": [{
                        "id": uuid,
                        "alterId": alter_id,
                        "security": security
                    }]
                }]
            }),
        ),
        ProtocolConfig::Trojan { password } => (
            "trojan",
            json!({
                "servers": [{
                    "address": node.server,
                    "port": node.server_port,
                    "password": password
                }]
            }),
        ),
        ProtocolConfig::Shadowsocks {
            method, password, ..
        } => (
            "shadowsocks",
            json!({
                "servers": [{
                    "address": node.server,
                    "port": node.server_port,
                    "method": method,
                    "password": password
                }]
            }),
        ),
        ProtocolConfig::Socks {
            username, password, ..
        } => {
            let mut srv = Map::new();
            srv.insert("address".into(), json!(node.server));
            srv.insert("port".into(), json!(node.server_port));
            if let Some(u) = username.as_deref().filter(|s| !s.is_empty()) {
                srv.insert(
                    "users".into(),
                    json!([{
                        "user": u,
                        "pass": password.as_deref().unwrap_or("")
                    }]),
                );
            }
            ("socks", json!({ "servers": [Value::Object(srv)] }))
        }
        ProtocolConfig::Http { username, password } => {
            let mut srv = Map::new();
            srv.insert("address".into(), json!(node.server));
            srv.insert("port".into(), json!(node.server_port));
            if let Some(u) = username.as_deref().filter(|s| !s.is_empty()) {
                srv.insert(
                    "users".into(),
                    json!([{
                        "user": u,
                        "pass": password.as_deref().unwrap_or("")
                    }]),
                );
            }
            ("http", json!({ "servers": [Value::Object(srv)] }))
        }
        ProtocolConfig::Hysteria2 { .. } => {
            return Err(ConfigError::UnsupportedProtocol {
                core: "xray",
                detail: "Hysteria2 is only supported by sing-box".to_string(),
            });
        }
        ProtocolConfig::Tuic { .. } => {
            return Err(ConfigError::UnsupportedProtocol {
                core: "xray",
                detail: "TUIC is only supported by sing-box".to_string(),
            });
        }
        ProtocolConfig::RawOutbound { .. } => unreachable!(),
    };

    let stream_settings = build_stream_settings(&node.transport, &node.tls, dialer_proxy);

    Ok(json!({
        "tag": tag,
        "protocol": protocol,
        "settings": settings,
        "streamSettings": stream_settings
    }))
}

fn inject_dialer_proxy(outbound_obj: &mut Map<String, Value>, dialer_proxy: &str) {
    let ss = outbound_obj
        .entry("streamSettings".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    if let Some(ss_map) = ss.as_object_mut() {
        let sockopt = ss_map
            .entry("sockopt".to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(so_map) = sockopt.as_object_mut() {
            so_map.insert("dialerProxy".to_string(), json!(dialer_proxy));
        }
    }
}

fn build_stream_settings(
    transport: &TransportConfig,
    tls: &TlsConfig,
    dialer_proxy: Option<&str>,
) -> Value {
    let mut ss = Map::new();

    match transport {
        TransportConfig::Tcp => {
            ss.insert("network".into(), json!("tcp"));
        }
        TransportConfig::Http { host, path } => {
            ss.insert("network".into(), json!("h2"));
            ss.insert(
                "httpSettings".into(),
                json!({
                    "host": host,
                    "path": if path.is_empty() { "/" } else { path }
                }),
            );
        }
        TransportConfig::Ws {
            path,
            host,
            headers,
            ..
        } => {
            ss.insert("network".into(), json!("ws"));
            let mut ws = Map::new();
            ws.insert("path".into(), json!(if path.is_empty() { "/" } else { path }));
            let mut hdrs = headers.clone();
            if let Some(h) = host.as_deref().filter(|s| !s.is_empty()) {
                hdrs.entry("Host".to_string()).or_insert_with(|| h.to_string());
            }
            if !hdrs.is_empty() {
                ws.insert("headers".into(), json!(hdrs));
            }
            ss.insert("wsSettings".into(), Value::Object(ws));
        }
        TransportConfig::Grpc {
            service_name,
            multi_mode,
        } => {
            ss.insert("network".into(), json!("grpc"));
            ss.insert(
                "grpcSettings".into(),
                json!({
                    "serviceName": service_name,
                    "multiMode": multi_mode
                }),
            );
        }
        TransportConfig::HttpUpgrade {
            path,
            host,
            headers,
        } => {
            ss.insert("network".into(), json!("httpupgrade"));
            let mut hu = Map::new();
            hu.insert("path".into(), json!(if path.is_empty() { "/" } else { path }));
            if let Some(h) = host.as_deref().filter(|s| !s.is_empty()) {
                hu.insert("host".into(), json!(h));
            }
            if !headers.is_empty() {
                hu.insert("headers".into(), json!(headers));
            }
            ss.insert("httpupgradeSettings".into(), Value::Object(hu));
        }
        TransportConfig::Xhttp {
            path,
            host,
            mode,
            extra,
        } => {
            ss.insert("network".into(), json!("xhttp"));
            let mut xh = Map::new();
            xh.insert("path".into(), json!(if path.is_empty() { "/" } else { path }));
            if let Some(h) = host.as_deref().filter(|s| !s.is_empty()) {
                xh.insert("host".into(), json!(h));
            }
            if let Some(m) = mode.as_deref().filter(|s| !s.is_empty()) {
                xh.insert("mode".into(), json!(m));
            }
            if let Some(ex) = extra {
                xh.insert("extra".into(), ex.clone());
            }
            ss.insert("xhttpSettings".into(), Value::Object(xh));
        }
    }

    match tls {
        TlsConfig::None => {
            ss.insert("security".into(), json!("none"));
        }
        TlsConfig::Tls {
            server_name,
            alpn,
            fingerprint,
            insecure,
        } => {
            ss.insert("security".into(), json!("tls"));
            let mut t = Map::new();
            if let Some(sni) = server_name.as_deref().filter(|s| !s.is_empty()) {
                t.insert("serverName".into(), json!(sni));
            }
            if !alpn.is_empty() {
                t.insert("alpn".into(), json!(alpn));
            }
            if let Some(fp) = fingerprint.as_deref().filter(|s| !s.is_empty()) {
                t.insert("fingerprint".into(), json!(fp));
            }
            if *insecure {
                t.insert("allowInsecure".into(), json!(true));
            }
            ss.insert("tlsSettings".into(), Value::Object(t));
        }
        TlsConfig::Reality {
            server_name,
            fingerprint,
            public_key,
            short_id,
            spider_x,
        } => {
            ss.insert("security".into(), json!("reality"));
            let mut r = Map::new();
            r.insert("serverName".into(), json!(server_name));
            r.insert(
                "fingerprint".into(),
                json!(fingerprint.as_deref().unwrap_or("chrome")),
            );
            r.insert("publicKey".into(), json!(public_key));
            r.insert("shortId".into(), json!(short_id.as_deref().unwrap_or("")));
            if let Some(spx) = spider_x.as_deref().filter(|s| !s.is_empty()) {
                r.insert("spiderX".into(), json!(spx));
            }
            ss.insert("realitySettings".into(), Value::Object(r));
        }
    }

    if let Some(dp) = dialer_proxy {
        ss.insert(
            "sockopt".into(),
            json!({
                "dialerProxy": dp
            }),
        );
    }

    Value::Object(ss)
}

pub fn build_socks_bridge_outbound(tag: &str, loopback_port: u16) -> Value {
    json!({
        "tag": tag,
        "protocol": "socks",
        "settings": {
            "servers": [{
                "address": "127.0.0.1",
                "port": loopback_port
            }]
        }
    })
}

/// Minimal Xray config for intermediate cross-core bridge segment or TUN backend.
pub fn build_bridge_segment_config(
    listen_port: u16,
    outbounds: Vec<Value>,
    final_tag: &str,
    log_level: &str,
) -> Value {
    let mut all_outbounds = reorder_default_first(outbounds, final_tag);
    all_outbounds.push(json!({ "tag": "direct", "protocol": "freedom" }));

    json!({
        "log": {
            "loglevel": xray_log_level(log_level)
        },
        "inbounds": [
            {
                "tag": "bridge-in",
                "listen": "127.0.0.1",
                "port": listen_port,
                "protocol": "socks",
                "settings": {
                    "udp": true
                }
            }
        ],
        "outbounds": all_outbounds
    })
}

/// Full user-facing Xray config (SOCKS on `socks_port`, HTTP on `http_port`).
pub fn build_primary_config(
    settings: &AppSettings,
    socks_port: u16,
    http_port: u16,
    outbounds: Vec<Value>,
    final_proxy_tag: &str,
    xray_asset_dir: Option<&Path>,
    reject_quic_udp_443: bool,
) -> Value {
    build_primary_config_ex(
        settings,
        socks_port,
        http_port,
        outbounds,
        final_proxy_tag,
        xray_asset_dir,
        reject_quic_udp_443,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn build_primary_config_ex(
    settings: &AppSettings,
    socks_port: u16,
    http_port: u16,
    outbounds: Vec<Value>,
    final_proxy_tag: &str,
    xray_asset_dir: Option<&Path>,
    reject_quic_udp_443: bool,
    enable_dns_hijack: bool,
) -> Value {
    let listen_addr = if settings.allow_lan { "0.0.0.0" } else { "127.0.0.1" };
    let default_tag = match settings.routing_mode {
        RoutingMode::Direct => "direct",
        _ => final_proxy_tag,
    };

    let mut all_outbounds = outbounds;
    all_outbounds.push(json!({ "tag": "direct", "protocol": "freedom" }));
    all_outbounds.push(json!({ "tag": "block", "protocol": "blackhole" }));
    if enable_dns_hijack {
        all_outbounds.push(json!({ "tag": "dns-out", "protocol": "dns" }));
    }
    all_outbounds = reorder_default_first(all_outbounds, default_tag);

    let mut rules: Vec<Value> = Vec::new();

    if enable_dns_hijack {
        rules.push(json!({
            "type": "field",
            "inboundTag": ["socks-in"],
            "port": "53",
            "outboundTag": "dns-out"
        }));
    }

    rules.push(json!({
        "type": "field",
        "ip": [
            "127.0.0.0/8",
            "10.0.0.0/8",
            "172.16.0.0/12",
            "192.168.0.0/16",
            "::1/128",
            "fc00::/7"
        ],
        "outboundTag": "direct"
    }));

    if reject_quic_udp_443 {
        rules.push(json!({
            "type": "field",
            "network": "udp",
            "port": "443",
            "outboundTag": "block"
        }));
    }

    if settings.routing_mode == RoutingMode::BypassCn {
        let has_geoip = xray_asset_dir
            .map(|d| d.join("geoip.dat").exists())
            .unwrap_or(false);
        let has_geosite = xray_asset_dir
            .map(|d| d.join("geosite.dat").exists())
            .unwrap_or(false);

        if has_geosite {
            rules.push(json!({
                "type": "field",
                "domain": ["geosite:cn", "geosite:private"],
                "outboundTag": "direct"
            }));
        } else {
            rules.push(json!({
                "type": "field",
                "domain": ["domain:cn", "domain:baidu.com", "domain:qq.com", "domain:taobao.com", "domain:jd.com", "domain:bilibili.com", "domain:aliyun.com"],
                "outboundTag": "direct"
            }));
        }

        if has_geoip {
            rules.push(json!({
                "type": "field",
                "ip": ["geoip:cn", "geoip:private"],
                "outboundTag": "direct"
            }));
        }
    }

    let mut root = Map::new();
    root.insert(
        "log".into(),
        json!({
            "loglevel": xray_log_level(&settings.log_level)
        }),
    );

    if enable_dns_hijack {
        root.insert("dns".into(), build_xray_dns_config(settings));
    }

    root.insert(
        "inbounds".into(),
        json!([
            {
                "tag": "socks-in",
                "listen": listen_addr,
                "port": socks_port,
                "protocol": "socks",
                "settings": { "udp": true },
                "sniffing": {
                    "enabled": true,
                    "destOverride": ["http", "tls", "quic"]
                }
            },
            {
                "tag": "http-in",
                "listen": listen_addr,
                "port": http_port,
                "protocol": "http",
                "sniffing": {
                    "enabled": true,
                    "destOverride": ["http", "tls", "quic"]
                }
            }
        ]),
    );
    root.insert("outbounds".into(), Value::Array(all_outbounds));
    root.insert(
        "routing".into(),
        json!({
            "domainStrategy": "IPIfNonMatch",
            "rules": rules
        }),
    );

    Value::Object(root)
}

fn build_xray_dns_config(settings: &AppSettings) -> Value {
    let remote = settings.dns_remote.trim();
    let remote_addr = if remote.is_empty() {
        "https://1.1.1.1/dns-query".to_string()
    } else if remote.eq_ignore_ascii_case("local") {
        "localhost".to_string()
    } else {
        remote.strip_prefix("udp://").unwrap_or(remote).to_string()
    };

    let direct = settings.dns_direct.trim();
    let direct_addr = if direct.is_empty() || direct.eq_ignore_ascii_case("local") {
        "223.5.5.5".to_string()
    } else if let Some(rest) = direct.strip_prefix("https://") {
        format!("https+local://{rest}")
    } else {
        direct.strip_prefix("udp://").unwrap_or(direct).to_string()
    };

    let mut servers: Vec<Value> = Vec::new();
    if settings.routing_mode == RoutingMode::Direct {
        servers.push(json!(direct_addr));
    } else {
        if settings.routing_mode == RoutingMode::BypassCn {
            servers.push(json!({
                "address": direct_addr,
                "domains": [
                    "domain:cn",
                    "domain:baidu.com",
                    "domain:qq.com",
                    "domain:taobao.com",
                    "domain:jd.com",
                    "domain:bilibili.com",
                    "domain:aliyun.com"
                ],
                "skipFallback": true
            }));
        }
        servers.push(json!(remote_addr));
    }

    json!({
        "servers": servers,
        "queryStrategy": "UseIPv4"
    })
}

/// In Xray, the first outbound in `outbounds` is the default fallback outbound.
fn reorder_default_first(mut outbounds: Vec<Value>, default_tag: &str) -> Vec<Value> {
    if let Some(pos) = outbounds
        .iter()
        .position(|v| v.get("tag").and_then(|t| t.as_str()) == Some(default_tag))
    {
        let item = outbounds.remove(pos);
        outbounds.insert(0, item);
    }
    outbounds
}

fn xray_log_level(level: &str) -> &'static str {
    match level.to_lowercase().as_str() {
        "trace" | "debug" => "debug",
        "info" => "info",
        "warn" | "warning" => "warning",
        "error" | "fatal" => "error",
        "none" | "off" => "none",
        _ => "warning",
    }
}
