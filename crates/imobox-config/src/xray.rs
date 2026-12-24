use std::path::Path;

use imobox_core::{
    AppSettings, NodeConfig, ProtocolConfig, RoutingMode, TlsConfig, TransportConfig,
};
use serde_json::{json, Map, Value};

use crate::ai_rules::AiAgentRuleSet;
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
            so_map
                .entry("tcpKeepAliveIdle".to_string())
                .or_insert_with(|| json!(30));
            so_map
                .entry("tcpKeepAliveInterval".to_string())
                .or_insert_with(|| json!(15));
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

    let mut sockopt = Map::new();
    sockopt.insert("tcpKeepAliveIdle".into(), json!(30));
    sockopt.insert("tcpKeepAliveInterval".into(), json!(15));
    if let Some(dp) = dialer_proxy {
        sockopt.insert("dialerProxy".into(), json!(dp));
    }
    ss.insert("sockopt".into(), Value::Object(sockopt));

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

/// Google/Play domains (including `.cn` endpoints used on China-ROM Android) that must
/// always stay on the proxy and remote DNS, taking precedence over `geosite:cn` / `domain:cn`.
const GOOGLE_PROXY_DOMAINS: &[&str] = &[
    "domain:googleapis.cn",
    "domain:google.cn",
    "domain:gstatic.cn",
    "domain:gvt1.com",
    "domain:xn--ngstr-lra8j.com",
    "domain:googleapis.com",
    "domain:gstatic.com",
    "domain:google.com",
];

/// Expanded fallback CN domain list used when `geosite.dat` is unavailable.
const CN_FALLBACK_DOMAINS: &[&str] = &[
    "domain:cn",
    "domain:baidu.com",
    "domain:bdstatic.com",
    "domain:qq.com",
    "domain:weixin.qq.com",
    "domain:wechat.com",
    "domain:tencent.com",
    "domain:gtimg.com",
    "domain:qpic.cn",
    "domain:taobao.com",
    "domain:tmall.com",
    "domain:alicdn.com",
    "domain:alipay.com",
    "domain:aliyun.com",
    "domain:jd.com",
    "domain:360buyimg.com",
    "domain:bilibili.com",
    "domain:bilivideo.com",
    "domain:hdslb.com",
    "domain:xiaomi.com",
    "domain:mi.com",
    "domain:miui.com",
    "domain:xiaomixiaoai.com",
    "domain:douyin.com",
    "domain:bytedance.com",
    "domain:byteimg.com",
    "domain:toutiao.com",
    "domain:weibo.com",
    "domain:zhihu.com",
    "domain:163.com",
    "domain:126.net",
    "domain:netease.com",
    "domain:meituan.com",
    "domain:pinduoduo.com",
    "domain:kuaishou.com",
    "domain:amap.com",
    "domain:huawei.com",
    "domain:oppo.com",
    "domain:vivo.com",
    "domain:iqiyi.com",
    "domain:youku.com",
    "domain:douban.com",
    "domain:csdn.net",
];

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
        &[],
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
    server_domains: &[String],
) -> Value {
    let listen_addr = if settings.allow_lan { "0.0.0.0" } else { "127.0.0.1" };
    let default_tag = match settings.routing_mode {
        RoutingMode::Direct => "direct",
        _ => final_proxy_tag,
    };

    let has_geoip = xray_asset_dir
        .map(|d| d.join("geoip.dat").exists())
        .unwrap_or(false);
    let has_geosite = xray_asset_dir
        .map(|d| d.join("geosite.dat").exists())
        .unwrap_or(false);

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
        rules.push(json!({
            "type": "field",
            "inboundTag": ["dns-direct"],
            "outboundTag": "direct"
        }));
        rules.push(json!({
            "type": "field",
            "inboundTag": ["dns-remote"],
            "outboundTag": default_tag
        }));
    }

    // Drop invalid unspecified-network traffic (e.g., 0.0.0.1 probes) locally
    rules.push(json!({
        "type": "field",
        "ip": ["0.0.0.0/8"],
        "outboundTag": "block"
    }));

    rules.push(json!({
        "type": "field",
        "ip": [
            "127.0.0.0/8",
            "10.0.0.0/8",
            "172.16.0.0/12",
            "192.168.0.0/16",
            "169.254.0.0/16",
            "224.0.0.0/4",
            "255.255.255.255/32",
            "::1/128",
            "fc00::/7",
            "fe80::/10"
        ],
        "outboundTag": "direct"
    }));

    let ai_rules = settings
        .ai_agent_optimize
        .then(|| AiAgentRuleSet::load(xray_asset_dir));

    if reject_quic_udp_443 {
        rules.push(json!({
            "type": "field",
            "network": "udp",
            "port": "443",
            "outboundTag": "block"
        }));
    } else if let Some(ref ai) = ai_rules {
        if ai.reject_quic_udp_443 && settings.routing_mode != RoutingMode::Direct {
            let ai_domains = ai.to_xray_domains();
            if !ai_domains.is_empty() {
                rules.push(json!({
                    "type": "field",
                    "network": "udp",
                    "port": "443",
                    "domain": ai_domains,
                    "outboundTag": "block"
                }));
            }
        }
    }

    if settings.routing_mode == RoutingMode::BypassCn {
        // Pin Gemini & Antigravity endpoints to proxy before matching `geosite:cn` / `domain:cn`
        if let Some(ref ai) = ai_rules {
            let ai_domains = ai.to_xray_domains();
            if !ai_domains.is_empty() {
                rules.push(json!({
                    "type": "field",
                    "domain": ai_domains,
                    "outboundTag": final_proxy_tag
                }));
            }
        }

        // Keep Google/Play `.cn` endpoints on proxy before matching `geosite:cn` / `domain:cn`
        rules.push(json!({
            "type": "field",
            "domain": GOOGLE_PROXY_DOMAINS,
            "outboundTag": final_proxy_tag
        }));

        if has_geosite {
            rules.push(json!({
                "type": "field",
                "domain": ["geosite:cn", "geosite:private"],
                "outboundTag": "direct"
            }));
        } else {
            rules.push(json!({
                "type": "field",
                "domain": CN_FALLBACK_DOMAINS,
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
        root.insert(
            "dns".into(),
            build_xray_dns_config(settings, has_geosite, server_domains, ai_rules.as_ref()),
        );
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
                    "destOverride": ["http", "tls", "quic"],
                    "routeOnly": true
                }
            },
            {
                "tag": "http-in",
                "listen": listen_addr,
                "port": http_port,
                "protocol": "http",
                "sniffing": {
                    "enabled": true,
                    "destOverride": ["http", "tls", "quic"],
                    "routeOnly": true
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

fn build_xray_dns_config(
    settings: &AppSettings,
    has_geosite: bool,
    server_domains: &[String],
    ai_rules: Option<&AiAgentRuleSet>,
) -> Value {
    let remote = settings.dns_remote.trim();
    let remote_addr = if remote.is_empty() {
        "https://1.1.1.1/dns-query".to_string()
    } else if remote.eq_ignore_ascii_case("local") {
        "localhost".to_string()
    } else {
        remote.strip_prefix("udp://").unwrap_or(remote).to_string()
    };

    let backup_remote_addr: Option<&'static str> = if remote_addr.eq_ignore_ascii_case("localhost") {
        None
    } else if remote_addr.contains("8.8.8.8") {
        Some("https://1.1.1.1/dns-query")
    } else {
        Some("https://8.8.8.8/dns-query")
    };

    let direct = settings.dns_direct.trim();
    let direct_addr = if direct.is_empty() || direct.eq_ignore_ascii_case("local") {
        "223.5.5.5".to_string()
    } else if let Some(rest) = direct.strip_prefix("https://") {
        format!("https+local://{rest}")
    } else if let Some(rest) = direct.strip_prefix("tcp://") {
        format!("tcp+local://{rest}")
    } else {
        direct.strip_prefix("udp://").unwrap_or(direct).to_string()
    };

    let mut servers: Vec<Value> = Vec::new();
    if settings.routing_mode == RoutingMode::Direct {
        servers.push(json!({
            "address": direct_addr,
            "tag": "dns-direct"
        }));
    } else {
        // Bootstrap proxy server domains directly so domain-based nodes never deadlock
        if !server_domains.is_empty() {
            let bootstrap_domains: Vec<String> = server_domains
                .iter()
                .map(|d| format!("full:{d}"))
                .collect();
            servers.push(json!({
                "address": direct_addr,
                "tag": "dns-direct",
                "domains": bootstrap_domains,
                "skipFallback": true,
                "finalQuery": true
            }));
        }

        if settings.routing_mode == RoutingMode::BypassCn {
            // Combine AI Agent (Gemini & Antigravity) + Google/Play proxy DNS overrides
            let mut remote_pinned_domains: Vec<String> = GOOGLE_PROXY_DOMAINS
                .iter()
                .map(|s| (*s).to_string())
                .collect();
            if let Some(ai) = ai_rules {
                for d in ai.to_xray_domains() {
                    if !remote_pinned_domains.contains(&d) {
                        remote_pinned_domains.push(d);
                    }
                }
            }

            // Keep Gemini/Antigravity & Google/Play `.cn` DNS resolution on remote proxy DNS
            // before `geosite:cn` / `domain:cn`
            if let Some(backup) = backup_remote_addr {
                servers.push(json!({
                    "address": remote_addr,
                    "tag": "dns-remote",
                    "domains": remote_pinned_domains,
                    "skipFallback": true
                }));
                servers.push(json!({
                    "address": backup,
                    "tag": "dns-remote",
                    "domains": remote_pinned_domains,
                    "skipFallback": true,
                    "finalQuery": true
                }));
            } else {
                servers.push(json!({
                    "address": remote_addr,
                    "tag": "dns-remote",
                    "domains": remote_pinned_domains,
                    "skipFallback": true,
                    "finalQuery": true
                }));
            }

            let direct_domains: Value = if has_geosite {
                json!(["geosite:cn", "geosite:private"])
            } else {
                json!(CN_FALLBACK_DOMAINS)
            };
            servers.push(json!({
                "address": direct_addr,
                "tag": "dns-direct",
                "domains": direct_domains,
                "skipFallback": true,
                "finalQuery": true
            }));
        }

        servers.push(json!({
            "address": remote_addr,
            "tag": "dns-remote"
        }));
        if let Some(backup) = backup_remote_addr {
            servers.push(json!({
                "address": backup,
                "tag": "dns-remote"
            }));
        }
    }

    json!({
        "servers": servers,
        "queryStrategy": "UseIPv4",
        "disableFallbackIfMatch": true,
        "serveStale": true,
        "serveExpiredTTL": 86400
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
