use imobox_core::{
    AppSettings, NodeConfig, ProtocolConfig, RoutingMode, TlsConfig, TransportConfig,
};
use serde_json::{json, Map, Value};
use std::path::Path;

use crate::ai_rules::AiAgentRuleSet;
use crate::ConfigError;

/// Builds a sing-box 1.11+ outbound JSON object from a unified `NodeConfig`.
pub fn build_outbound(
    tag: &str,
    node: &NodeConfig,
    detour: Option<&str>,
) -> Result<Value, ConfigError> {
    if let ProtocolConfig::RawOutbound { core, outbound } = &node.protocol {
        if *core != imobox_core::CoreType::SingBox {
            return Err(ConfigError::UnsupportedProtocol {
                core: "sing-box",
                detail: "raw Xray outbound cannot be compiled into sing-box".to_string(),
            });
        }
        let mut cloned = outbound.clone();
        if let Some(obj) = cloned.as_object_mut() {
            obj.insert("tag".to_string(), json!(tag));
            if let Some(d) = detour {
                obj.insert("detour".to_string(), json!(d));
            }
        }
        return Ok(cloned);
    }

    let mut obj = Map::new();
    obj.insert("tag".into(), json!(tag));
    obj.insert("server".into(), json!(node.server));
    obj.insert("server_port".into(), json!(node.server_port));
    // Relax default 5s connect timeout for mobile/high-latency links & keep long-lived AI streams alive
    obj.insert("connect_timeout".into(), json!("15s"));
    obj.insert("tcp_keep_alive".into(), json!("30s"));
    obj.insert("tcp_keep_alive_interval".into(), json!("15s"));

    if let Some(d) = detour {
        obj.insert("detour".into(), json!(d));
    }

    match &node.protocol {
        ProtocolConfig::Vless {
            uuid,
            flow,
            packet_encoding,
            ..
        } => {
            obj.insert("type".into(), json!("vless"));
            obj.insert("uuid".into(), json!(uuid));
            if let Some(f) = flow.as_deref().filter(|s| !s.is_empty()) {
                obj.insert("flow".into(), json!(f));
            }
            if let Some(pe) = packet_encoding.as_deref().filter(|s| !s.is_empty()) {
                obj.insert("packet_encoding".into(), json!(pe));
            } else {
                obj.insert("packet_encoding".into(), json!("xudp"));
            }
            apply_tls(&mut obj, &node.tls);
            apply_transport(&mut obj, &node.transport)?;
        }
        ProtocolConfig::Vmess {
            uuid,
            alter_id,
            security,
        } => {
            obj.insert("type".into(), json!("vmess"));
            obj.insert("uuid".into(), json!(uuid));
            obj.insert("alter_id".into(), json!(alter_id));
            obj.insert("security".into(), json!(security));
            apply_tls(&mut obj, &node.tls);
            apply_transport(&mut obj, &node.transport)?;
        }
        ProtocolConfig::Trojan { password } => {
            obj.insert("type".into(), json!("trojan"));
            obj.insert("password".into(), json!(password));
            apply_tls(&mut obj, &node.tls);
            apply_transport(&mut obj, &node.transport)?;
        }
        ProtocolConfig::Shadowsocks {
            method,
            password,
            plugin,
            plugin_opts,
        } => {
            obj.insert("type".into(), json!("shadowsocks"));
            obj.insert("method".into(), json!(method));
            obj.insert("password".into(), json!(password));
            if let Some(pl) = plugin.as_deref().filter(|s| !s.is_empty()) {
                obj.insert("plugin".into(), json!(pl));
                if let Some(opts) = plugin_opts.as_deref().filter(|s| !s.is_empty()) {
                    obj.insert("plugin_opts".into(), json!(opts));
                }
            }
        }
        ProtocolConfig::Hysteria2 {
            password,
            obfs,
            obfs_password,
            up_mbps,
            down_mbps,
            ports,
        } => {
            obj.insert("type".into(), json!("hysteria2"));
            obj.insert("password".into(), json!(password));
            if let Some(up) = up_mbps {
                obj.insert("up_mbps".into(), json!(up));
            }
            if let Some(down) = down_mbps {
                obj.insert("down_mbps".into(), json!(down));
            }
            if let Some(o) = obfs.as_deref().filter(|s| !s.is_empty()) {
                let mut obfs_obj = Map::new();
                obfs_obj.insert("type".into(), json!(o));
                if let Some(op) = obfs_password.as_deref().filter(|s| !s.is_empty()) {
                    obfs_obj.insert("password".into(), json!(op));
                }
                obj.insert("obfs".into(), Value::Object(obfs_obj));
            }
            if let Some(p) = ports.as_deref().filter(|s| !s.is_empty()) {
                let normalized: Vec<String> = p
                    .split(',')
                    .map(|seg| seg.trim().replace('-', ":"))
                    .filter(|s| !s.is_empty())
                    .collect();
                if !normalized.is_empty() {
                    obj.insert("server_ports".into(), json!(normalized));
                }
            }
            apply_tls(&mut obj, &node.tls);
        }
        ProtocolConfig::Tuic {
            uuid,
            password,
            congestion_control,
            udp_relay_mode,
            zero_rtt_handshake,
        } => {
            obj.insert("type".into(), json!("tuic"));
            obj.insert("uuid".into(), json!(uuid));
            obj.insert("password".into(), json!(password));
            if let Some(cc) = congestion_control.as_deref().filter(|s| !s.is_empty()) {
                obj.insert("congestion_control".into(), json!(cc));
            }
            if let Some(urm) = udp_relay_mode.as_deref().filter(|s| !s.is_empty()) {
                obj.insert("udp_relay_mode".into(), json!(urm));
            }
            if *zero_rtt_handshake {
                obj.insert("zero_rtt_handshake".into(), json!(true));
            }
            apply_tls(&mut obj, &node.tls);
        }
        ProtocolConfig::Socks {
            username,
            password,
            version,
        } => {
            obj.insert("type".into(), json!("socks"));
            obj.insert("version".into(), json!(version));
            if let Some(u) = username.as_deref().filter(|s| !s.is_empty()) {
                obj.insert("username".into(), json!(u));
            }
            if let Some(p) = password.as_deref().filter(|s| !s.is_empty()) {
                obj.insert("password".into(), json!(p));
            }
        }
        ProtocolConfig::Http { username, password } => {
            obj.insert("type".into(), json!("http"));
            if let Some(u) = username.as_deref().filter(|s| !s.is_empty()) {
                obj.insert("username".into(), json!(u));
            }
            if let Some(p) = password.as_deref().filter(|s| !s.is_empty()) {
                obj.insert("password".into(), json!(p));
            }
            apply_tls(&mut obj, &node.tls);
        }
        ProtocolConfig::RawOutbound { .. } => unreachable!(),
    }

    Ok(Value::Object(obj))
}

fn apply_tls(obj: &mut Map<String, Value>, tls: &TlsConfig) {
    match tls {
        TlsConfig::None => {}
        TlsConfig::Tls {
            server_name,
            alpn,
            fingerprint,
            insecure,
        } => {
            let mut m = Map::new();
            m.insert("enabled".into(), json!(true));
            if let Some(sni) = server_name.as_deref().filter(|s| !s.is_empty()) {
                m.insert("server_name".into(), json!(sni));
            }
            if !alpn.is_empty() {
                m.insert("alpn".into(), json!(alpn));
            }
            if *insecure {
                m.insert("insecure".into(), json!(true));
            }
            if let Some(fp) = fingerprint.as_deref().filter(|s| !s.is_empty()) {
                m.insert("utls".into(), json!({ "enabled": true, "fingerprint": fp }));
            }
            obj.insert("tls".into(), Value::Object(m));
        }
        TlsConfig::Reality {
            server_name,
            fingerprint,
            public_key,
            short_id,
            ..
        } => {
            let mut m = Map::new();
            m.insert("enabled".into(), json!(true));
            m.insert("server_name".into(), json!(server_name));
            m.insert(
                "utls".into(),
                json!({
                    "enabled": true,
                    "fingerprint": fingerprint.as_deref().unwrap_or("chrome")
                }),
            );
            let mut reality = Map::new();
            reality.insert("enabled".into(), json!(true));
            reality.insert("public_key".into(), json!(public_key));
            if let Some(sid) = short_id.as_deref().filter(|s| !s.is_empty()) {
                reality.insert("short_id".into(), json!(sid));
            }
            m.insert("reality".into(), Value::Object(reality));
            obj.insert("tls".into(), Value::Object(m));
        }
    }
}

fn apply_transport(obj: &mut Map<String, Value>, transport: &TransportConfig) -> Result<(), ConfigError> {
    match transport {
        TransportConfig::Tcp => {}
        TransportConfig::Http { host, path } => {
            let mut m = Map::new();
            m.insert("type".into(), json!("http"));
            if !host.is_empty() {
                m.insert("host".into(), json!(host));
            }
            if !path.is_empty() {
                m.insert("path".into(), json!(path));
            }
            obj.insert("transport".into(), Value::Object(m));
        }
        TransportConfig::Ws {
            path,
            host,
            headers,
            max_early_data,
            early_data_header_name,
        } => {
            let mut m = Map::new();
            m.insert("type".into(), json!("ws"));
            m.insert("path".into(), json!(if path.is_empty() { "/" } else { path }));
            let mut hdrs = headers.clone();
            if let Some(h) = host.as_deref().filter(|s| !s.is_empty()) {
                hdrs.entry("Host".to_string()).or_insert_with(|| h.to_string());
            }
            if !hdrs.is_empty() {
                m.insert("headers".into(), json!(hdrs));
            }
            if let Some(ed) = max_early_data {
                m.insert("max_early_data".into(), json!(ed));
            }
            if let Some(eh) = early_data_header_name.as_deref().filter(|s| !s.is_empty()) {
                m.insert("early_data_header_name".into(), json!(eh));
            }
            obj.insert("transport".into(), Value::Object(m));
        }
        TransportConfig::Grpc { service_name, .. } => {
            obj.insert(
                "transport".into(),
                json!({
                    "type": "grpc",
                    "service_name": service_name
                }),
            );
        }
        TransportConfig::HttpUpgrade {
            path,
            host,
            headers,
        } => {
            let mut m = Map::new();
            m.insert("type".into(), json!("httpupgrade"));
            m.insert("path".into(), json!(if path.is_empty() { "/" } else { path }));
            if let Some(h) = host.as_deref().filter(|s| !s.is_empty()) {
                m.insert("host".into(), json!(h));
            }
            if !headers.is_empty() {
                m.insert("headers".into(), json!(headers));
            }
            obj.insert("transport".into(), Value::Object(m));
        }
        TransportConfig::Xhttp { .. } => {
            return Err(ConfigError::UnsupportedProtocol {
                core: "sing-box",
                detail: "XHTTP (SplitHTTP) transport requires Xray core".to_string(),
            });
        }
    }
    Ok(())
}

pub fn build_socks_bridge_outbound(tag: &str, loopback_port: u16) -> Value {
    json!({
        "type": "socks",
        "tag": tag,
        "server": "127.0.0.1",
        "server_port": loopback_port,
        "version": "5"
    })
}

/// Builds a minimal sing-box config for an intermediate cross-core bridge segment.
/// Zero DNS/rule overhead -> ultra-low RAM.
pub fn build_bridge_segment_config(
    listen_port: u16,
    outbounds: Vec<Value>,
    final_tag: &str,
    log_level: &str,
) -> Value {
    build_bridge_segment_config_ex(listen_port, outbounds, final_tag, log_level, None)
}

pub fn build_bridge_segment_config_ex(
    listen_port: u16,
    mut outbounds: Vec<Value>,
    final_tag: &str,
    log_level: &str,
    protect_path: Option<&str>,
) -> Value {
    let mut direct = json!({ "type": "direct", "tag": "direct", "connect_timeout": "15s" });
    if let Some(pp) = protect_path.filter(|s| !s.is_empty()) {
        apply_protect_path_to_outbounds(&mut outbounds, pp);
        if let Some(obj) = direct.as_object_mut() {
            obj.insert("protect_path".into(), json!(pp));
        }
    }
    let mut all_outbounds = outbounds;
    all_outbounds.push(direct);

    json!({
        "log": {
            "level": log_level,
            "timestamp": true
        },
        "inbounds": [
            {
                "type": "socks",
                "tag": "bridge-in",
                "listen": "127.0.0.1",
                "listen_port": listen_port
            }
        ],
        "outbounds": all_outbounds,
        "route": {
            "final": final_tag
        }
    })
}

fn apply_protect_path_to_outbounds(outbounds: &mut [Value], protect_path: &str) {
    for ob in outbounds.iter_mut() {
        let Some(obj) = ob.as_object_mut() else {
            continue;
        };
        // Skip detoured hops (they dial through another outbound) and local loopback bridges
        let has_detour = obj
            .get("detour")
            .and_then(|v| v.as_str())
            .map(|s| !s.is_empty())
            .unwrap_or(false);
        let is_loopback_bridge = obj.get("server").and_then(|v| v.as_str()) == Some("127.0.0.1");
        let ob_type = obj.get("type").and_then(|v| v.as_str()).unwrap_or("");
        if !has_detour && !is_loopback_bridge && ob_type != "block" && ob_type != "dns" {
            obj.insert("protect_path".into(), json!(protect_path));
        }
    }
}

const GOOGLE_PROXY_SUFFIXES: &[&str] = &[
    ".googleapis.cn",
    ".google.cn",
    ".gstatic.cn",
    ".gvt1.com",
    ".xn--ngstr-lra8j.com",
    ".googleapis.com",
    ".gstatic.com",
    ".google.com",
];

const CN_FALLBACK_SUFFIXES: &[&str] = &[
    ".cn",
    ".baidu.com",
    ".bdstatic.com",
    ".qq.com",
    ".weixin.qq.com",
    ".wechat.com",
    ".tencent.com",
    ".gtimg.com",
    ".qpic.cn",
    ".taobao.com",
    ".tmall.com",
    ".alicdn.com",
    ".alipay.com",
    ".aliyun.com",
    ".jd.com",
    ".360buyimg.com",
    ".bilibili.com",
    ".bilivideo.com",
    ".hdslb.com",
    ".xiaomi.com",
    ".mi.com",
    ".miui.com",
    ".xiaomixiaoai.com",
    ".douyin.com",
    ".bytedance.com",
    ".byteimg.com",
    ".toutiao.com",
    ".weibo.com",
    ".zhihu.com",
    ".163.com",
    ".126.net",
    ".netease.com",
    ".meituan.com",
    ".pinduoduo.com",
    ".kuaishou.com",
    ".amap.com",
    ".huawei.com",
    ".oppo.com",
    ".vivo.com",
    ".iqiyi.com",
    ".youku.com",
    ".douban.com",
    ".csdn.net",
];

/// Builds a full user-facing sing-box 1.12+ config (used both for primary sing-box
/// and for sing-box TUN gateway forwarding to Xray).
pub fn build_primary_config(
    settings: &AppSettings,
    outbounds: Vec<Value>,
    final_proxy_tag: &str,
    enable_tun: bool,
    bypass_process_names: &[String],
    rule_set_dir: Option<&Path>,
    reject_quic_udp_443: bool,
) -> Value {
    build_primary_config_ex(
        settings,
        outbounds,
        final_proxy_tag,
        enable_tun,
        bypass_process_names,
        rule_set_dir,
        reject_quic_udp_443,
        true,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn build_primary_config_ex(
    settings: &AppSettings,
    mut outbounds: Vec<Value>,
    final_proxy_tag: &str,
    enable_tun: bool,
    bypass_process_names: &[String],
    rule_set_dir: Option<&Path>,
    reject_quic_udp_443: bool,
    auto_detect_interface: bool,
    protect_path: Option<&str>,
) -> Value {
    let listen_addr = if settings.allow_lan { "0.0.0.0" } else { "127.0.0.1" };
    let mut inbounds = vec![json!({
        "type": "mixed",
        "tag": "mixed-in",
        "listen": listen_addr,
        "listen_port": settings.mixed_port
    })];

    if enable_tun {
        let mut tun = Map::new();
        tun.insert("type".into(), json!("tun"));
        tun.insert("tag".into(), json!("tun-in"));
        // macOS Darwin utun requires `utun[0-9]*` naming; omit to let sing-box auto-allocate free utunX.
        #[cfg(not(target_os = "macos"))]
        tun.insert("interface_name".into(), json!("imobox-tun"));
        tun.insert("address".into(), json!(["172.19.0.1/30"]));
        tun.insert("mtu".into(), json!(settings.tun_mtu));
        tun.insert("auto_route".into(), json!(true));
        tun.insert("strict_route".into(), json!(true));
        tun.insert("stack".into(), json!(settings.tun_stack));
        tun.insert(
            "route_exclude_address".into(),
            json!(["127.0.0.0/8", "::1/128"]),
        );
        inbounds.push(Value::Object(tun));
    }

    let protect = protect_path.filter(|s| !s.is_empty());
    let mut direct_ob = json!({
        "type": "direct",
        "tag": "direct",
        "connect_timeout": "15s"
    });
    if let Some(pp) = protect {
        apply_protect_path_to_outbounds(&mut outbounds, pp);
        if let Some(obj) = direct_ob.as_object_mut() {
            obj.insert("protect_path".into(), json!(pp));
        }
    }

    let mut all_outbounds = outbounds;
    all_outbounds.push(direct_ob);

    let mut route_rules: Vec<Value> = vec![
        json!({ "port": 53, "action": "hijack-dns" }),
        json!({ "action": "sniff" }),
        json!({ "protocol": "dns", "action": "hijack-dns" }),
        json!({ "ip_cidr": ["0.0.0.0/8"], "action": "reject" }),
        json!({ "ip_is_private": true, "outbound": "direct" }),
    ];

    // Prevent Windows TUN routing loops when downstream cores (e.g. xray.exe) run alongside TUN
    if enable_tun && !bypass_process_names.is_empty() {
        route_rules.push(json!({
            "process_name": bypass_process_names,
            "outbound": "direct"
        }));
    }

    let ai_rules = settings
        .ai_agent_optimize
        .then(|| AiAgentRuleSet::load(rule_set_dir));

    // Reject QUIC (UDP/443) locally in 0ms when forwarding through XTLS Vision,
    // preventing wasted upstream TCP handshakes & "XTLS rejected UDP/443 traffic" spam.
    if reject_quic_udp_443 {
        route_rules.push(json!({
            "network": "udp",
            "port": 443,
            "action": "reject"
        }));
    } else if let Some(ref ai) = ai_rules {
        // Force Gemini & Antigravity gRPC/SSE/H2 streaming onto reliable TCP/TLS instead of
        // UDP/QUIC over proxy tunnels, preventing stalled AI Agent tool calls & stream drops.
        if ai.reject_quic_udp_443 && settings.routing_mode != RoutingMode::Direct {
            let mut quic_rule = Map::new();
            quic_rule.insert("network".into(), json!("udp"));
            quic_rule.insert("port".into(), json!(443));
            if !ai.domains.is_empty() {
                quic_rule.insert("domain".into(), json!(ai.domains));
            }
            let suffixes = ai.to_singbox_suffixes();
            if !suffixes.is_empty() {
                quic_rule.insert("domain_suffix".into(), json!(suffixes));
            }
            quic_rule.insert("action".into(), json!("reject"));
            route_rules.push(Value::Object(quic_rule));
        }
    }

    let mut rule_sets: Vec<Value> = Vec::new();
    let mut has_geosite_cn = false;
    let final_tag = match settings.routing_mode {
        RoutingMode::Direct => "direct",
        RoutingMode::Global => final_proxy_tag,
        RoutingMode::BypassCn => {
            // Pin Gemini & Antigravity endpoints to proxy before any CN rules
            if let Some(ref ai) = ai_rules {
                let mut ai_route = Map::new();
                if !ai.domains.is_empty() {
                    ai_route.insert("domain".into(), json!(ai.domains));
                }
                let suffixes = ai.to_singbox_suffixes();
                if !suffixes.is_empty() {
                    ai_route.insert("domain_suffix".into(), json!(suffixes));
                }
                ai_route.insert("outbound".into(), json!(final_proxy_tag));
                route_rules.push(Value::Object(ai_route));
            }

            // Keep Google/Play `.cn` endpoints on proxy before matching `geosite-cn` / `.cn`
            route_rules.push(json!({
                "domain_suffix": GOOGLE_PROXY_SUFFIXES,
                "outbound": final_proxy_tag
            }));

            let mut has_srs = false;
            if let Some(dir) = rule_set_dir {
                let geosite_cn = dir.join("geosite-cn.srs");
                let geoip_cn = dir.join("geoip-cn.srs");
                let mut rs_tags = Vec::new();
                if geosite_cn.exists() {
                    rule_sets.push(json!({
                        "tag": "geosite-cn",
                        "type": "local",
                        "format": "binary",
                        "path": geosite_cn.to_string_lossy()
                    }));
                    rs_tags.push("geosite-cn");
                    has_geosite_cn = true;
                    has_srs = true;
                }
                if geoip_cn.exists() {
                    rule_sets.push(json!({
                        "tag": "geoip-cn",
                        "type": "local",
                        "format": "binary",
                        "path": geoip_cn.to_string_lossy()
                    }));
                    rs_tags.push("geoip-cn");
                    has_srs = true;
                }
                if !rs_tags.is_empty() {
                    route_rules.push(json!({
                        "rule_set": rs_tags,
                        "outbound": "direct"
                    }));
                }
            }
            if !has_srs {
                // Lightweight built-in fallback when .srs files are not installed yet
                route_rules.push(json!({
                    "domain_suffix": CN_FALLBACK_SUFFIXES,
                    "outbound": "direct"
                }));
            }
            final_proxy_tag
        }
    };

    let mut route = Map::new();
    if auto_detect_interface {
        route.insert("auto_detect_interface".into(), json!(true));
    }
    route.insert("default_domain_resolver".into(), json!("dns-direct"));
    route.insert("rules".into(), Value::Array(route_rules));
    if !rule_sets.is_empty() {
        route.insert("rule_set".into(), Value::Array(rule_sets));
    }
    route.insert("final".into(), json!(final_tag));

    let dns = build_dns_config(
        settings,
        final_proxy_tag,
        has_geosite_cn,
        ai_rules.as_ref(),
        protect,
    );

    json!({
        "log": {
            "level": settings.log_level,
            "timestamp": true
        },
        "dns": dns,
        "inbounds": inbounds,
        "outbounds": all_outbounds,
        "route": Value::Object(route)
    })
}

fn is_ip_host(host: &str) -> bool {
    host.trim_matches(|c| c == '[' || c == ']')
        .parse::<std::net::IpAddr>()
        .is_ok()
}

fn dns_addr_needs_domain_resolver(addr: &str) -> bool {
    let trimmed = addr.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("local") {
        return false;
    }
    let host = if let Some(rest) = trimmed.strip_prefix("https://") {
        let hp = rest.split_once('/').map(|(h, _)| h).unwrap_or(rest);
        split_dns_host_port(hp, 443).0
    } else if let Some(rest) = trimmed.strip_prefix("tls://") {
        split_dns_host_port(rest, 853).0
    } else {
        let raw = trimmed.strip_prefix("udp://").unwrap_or(trimmed);
        split_dns_host_port(raw, 53).0
    };
    !host.is_empty() && !is_ip_host(&host)
}

fn build_dns_server(
    tag: &str,
    addr: &str,
    detour: Option<&str>,
    domain_resolver: Option<&str>,
    protect_path: Option<&str>,
) -> Value {
    let trimmed = addr.trim();
    let mut obj = Map::new();
    obj.insert("tag".into(), json!(tag));

    let mut host_is_domain = false;
    let mut is_local = false;
    if let Some(rest) = trimmed.strip_prefix("https://") {
        let (host_port, path) = match rest.split_once('/') {
            Some((hp, p)) => (hp, format!("/{p}")),
            None => (rest, "/dns-query".to_string()),
        };
        let (host, port) = split_dns_host_port(host_port, 443);
        host_is_domain = !is_ip_host(&host);
        obj.insert("type".into(), json!("https"));
        obj.insert("server".into(), json!(host));
        if port != 443 {
            obj.insert("server_port".into(), json!(port));
        }
        if path != "/dns-query" {
            obj.insert("path".into(), json!(path));
        }
    } else if let Some(rest) = trimmed.strip_prefix("tls://") {
        let (host, port) = split_dns_host_port(rest, 853);
        host_is_domain = !is_ip_host(&host);
        obj.insert("type".into(), json!("tls"));
        obj.insert("server".into(), json!(host));
        if port != 853 {
            obj.insert("server_port".into(), json!(port));
        }
    } else if trimmed.eq_ignore_ascii_case("local") {
        is_local = true;
        obj.insert("type".into(), json!("local"));
    } else {
        let raw = trimmed.strip_prefix("udp://").unwrap_or(trimmed);
        let (host, port) = split_dns_host_port(raw, 53);
        host_is_domain = !is_ip_host(&host);
        obj.insert("type".into(), json!("udp"));
        obj.insert("server".into(), json!(host));
        if port != 53 {
            obj.insert("server_port".into(), json!(port));
        }
    }

    if host_is_domain {
        if let Some(dr) = domain_resolver {
            obj.insert("domain_resolver".into(), json!(dr));
        }
    }

    if let Some(d) = detour {
        obj.insert("detour".into(), json!(d));
    } else if !is_local {
        if let Some(pp) = protect_path {
            obj.insert("protect_path".into(), json!(pp));
        }
    }
    Value::Object(obj)
}

fn split_dns_host_port(input: &str, default_port: u16) -> (String, u16) {
    if let Some(stripped) = input.strip_prefix('[') {
        if let Some((h, rest)) = stripped.split_once(']') {
            let p = rest
                .strip_prefix(':')
                .and_then(|s| s.parse::<u16>().ok())
                .unwrap_or(default_port);
            return (h.to_string(), p);
        }
    }
    if let Some((h, p_str)) = input.rsplit_once(':') {
        if let Ok(p) = p_str.parse::<u16>() {
            return (h.to_string(), p);
        }
    }
    (input.to_string(), default_port)
}

fn build_dns_config(
    settings: &AppSettings,
    proxy_tag: &str,
    has_geosite_cn: bool,
    ai_rules: Option<&AiAgentRuleSet>,
    protect_path: Option<&str>,
) -> Value {
    let direct_needs_bootstrap = dns_addr_needs_domain_resolver(&settings.dns_direct);
    let remote_resolver = if direct_needs_bootstrap {
        "dns-bootstrap"
    } else {
        "dns-direct"
    };

    let mut servers = vec![
        build_dns_server(
            "dns-remote",
            &settings.dns_remote,
            Some(proxy_tag),
            Some(remote_resolver),
            None,
        ),
        build_dns_server(
            "dns-direct",
            &settings.dns_direct,
            None,
            direct_needs_bootstrap.then_some("dns-bootstrap"),
            protect_path,
        ),
    ];
    if direct_needs_bootstrap {
        let mut boot = json!({
            "tag": "dns-bootstrap",
            "type": "udp",
            "server": "223.5.5.5"
        });
        if let Some(pp) = protect_path {
            if let Some(obj) = boot.as_object_mut() {
                obj.insert("protect_path".into(), json!(pp));
            }
        }
        servers.push(boot);
    }

    let mut rules: Vec<Value> = Vec::new();
    if settings.routing_mode == RoutingMode::BypassCn {
        // Pin Gemini & Antigravity DNS resolution to remote proxy DNS before CN rules
        if let Some(ai) = ai_rules {
            let mut ai_dns = Map::new();
            if !ai.domains.is_empty() {
                ai_dns.insert("domain".into(), json!(ai.domains));
            }
            let suffixes = ai.to_singbox_suffixes();
            if !suffixes.is_empty() {
                ai_dns.insert("domain_suffix".into(), json!(suffixes));
            }
            ai_dns.insert("server".into(), json!("dns-remote"));
            rules.push(Value::Object(ai_dns));
        }

        // Keep Google/Play `.cn` DNS resolution on remote proxy DNS before `geosite-cn` / `.cn`
        rules.push(json!({
            "domain_suffix": GOOGLE_PROXY_SUFFIXES,
            "server": "dns-remote"
        }));

        if has_geosite_cn {
            rules.push(json!({
                "rule_set": ["geosite-cn"],
                "server": "dns-direct"
            }));
        } else {
            rules.push(json!({
                "domain_suffix": CN_FALLBACK_SUFFIXES,
                "server": "dns-direct"
            }));
        }
    }

    let final_dns = match settings.routing_mode {
        RoutingMode::Direct => "dns-direct",
        _ => "dns-remote",
    };

    let mut dns = Map::new();
    dns.insert("servers".into(), Value::Array(servers));
    if !rules.is_empty() {
        dns.insert("rules".into(), Value::Array(rules));
    }
    dns.insert("final".into(), json!(final_dns));
    dns.insert("strategy".into(), json!("prefer_ipv4"));
    Value::Object(dns)
}
